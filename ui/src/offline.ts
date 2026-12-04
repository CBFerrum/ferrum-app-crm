// A salesperson's day without a connection (Ferrum docs/offline.md, design S13 A1). Today's list, as last loaded, is a cached
// read: kept for the person signed in under the workspace's lease, and forgotten when it ends, when someone else signs in on the
// device, or when they sign out (the kit's `sweep` and `forgetCached` delete it by its name). What the person does offline
// (a new activity, ticking one off) is work not sent yet: the kit's outbox keeps it for them, whatever the lease, and sends it
// in order with its key when the connection is back. A new activity carries a ref (`client_ref`), so sent twice it is made once.

import { api, cacheName, offlineEnv, outbox, pendingName, renewOfflineLease, sweep, type Refused, type Step } from "@ferrum/client";

/** Whether an error means the server could not be reached (or the session ended): Today is then read from the device. */
export function unreachable(e: unknown): boolean {
  if (e instanceof TypeError || (e instanceof DOMException && (e.name === "TimeoutError" || e.name === "AbortError"))) return true;
  const status = (e as { status?: number } | null)?.status;
  return status === 0 || status === 401 || status === 408 || (typeof status === "number" && status >= 500);
}

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;
const storage = (): Store | undefined => offlineEnv().storage;

/** What a device keeps of an activity, a deal or a lead: only what Today shows. */
export interface KeptTask {
  id: string;
  subject?: string | null;
  activity_type?: string | null;
  due_at?: string | null;
  opportunity?: string | null;
  lead?: string | null;
  _titles?: Record<string, string>;
}
export interface KeptFollowUp {
  id: string;
  title?: string | null;
  lead_name?: string | null;
  organization_name?: string | null;
  next_follow_up?: string | null;
  sales_stage?: string | null;
  phone?: string | null;
}
export interface KeptToday {
  /** When it was loaded, and for whom (the page opens without asking the server who is signed in). */
  at: string;
  email: string;
  tasks: KeptTask[];
  deals: KeptFollowUp[];
  leads: KeptFollowUp[];
}

/** At most this many of each are kept on a device. */
export const KEEP_AT_MOST = 500;
const WEEK = 7 * 86_400_000;

function keep<T>(name: string | null, value: T, store: Store | undefined): boolean {
  if (!name || !store) return false;
  try {
    store.setItem(name, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

function kept<T>(name: string | null, store: Store | undefined): T | null {
  if (!name || !store) return null;
  try {
    const v = store.getItem(name);
    return v ? (JSON.parse(v) as T) : null;
  } catch {
    return null;
  }
}

/** Keeps Today for when there is no connection: the open activities due within the week, and the deals and leads to follow up.
 *  Nothing is written, and false returned, when the lease does not let this device keep anything (`cacheName` is then null). */
export function keepToday(data: { email: string; tasks: KeptTask[]; deals: KeptFollowUp[]; leads: KeptFollowUp[] }, store = storage(), now = new Date()): boolean {
  const horizon = now.getTime() + WEEK;
  const row = <T extends { id: string }>(r: T, fields: (keyof T)[]) => Object.fromEntries(fields.filter((f) => r[f] !== undefined).map((f) => [f, r[f]])) as unknown as T;
  const value: KeptToday = {
    at: now.toISOString(),
    email: data.email,
    tasks: data.tasks
      .filter((t) => !t.due_at || Date.parse(t.due_at) <= horizon)
      .slice(0, KEEP_AT_MOST)
      .map((t) => row(t, ["id", "subject", "activity_type", "due_at", "opportunity", "lead", "_titles"])),
    deals: data.deals.slice(0, KEEP_AT_MOST).map((d) => row(d, ["id", "title", "next_follow_up", "sales_stage"])),
    leads: data.leads.slice(0, KEEP_AT_MOST).map((l) => row(l, ["id", "lead_name", "organization_name", "next_follow_up", "phone"])),
  };
  return keep(cacheName(offlineEnv(), "crm", "today"), value, store);
}

/** Today as last loaded on this device, when the lease still covers it. */
export function readToday(store = storage()): KeptToday | null {
  return kept<KeptToday>(cacheName(offlineEnv(), "crm", "today"), store);
}

// ───────────────────────────── work not sent yet ─────────────────────────────

type Deps = Parameters<typeof outbox>[1];
export const box = (deps?: Deps) => outbox("crm", deps);
export type StepInput = Omit<Step, "key" | "app"> & { key: string };

/** The step that makes an activity: the form's values and the ref the device made it under. */
export function createStep(values: Record<string, unknown>, ref: string, label: string, at = new Date().toISOString()): StepInput {
  return { key: `crm:activity:${ref}`, group: `activity:${ref}`, label, at, request: { method: "POST", path: "/api/v1/Activity", body: { ...values, client_ref: ref } } };
}

/** The step that ticks an activity off, under the key of that activity: once, however often it is sent. */
export function completeStep(id: string, group: string, label: string, at = new Date().toISOString()): StepInput {
  return { key: `crm:complete:${id}`, group, label, at, request: { method: "POST", path: `/api/v1/Activity/${encodeURIComponent(id)}/actions/complete`, body: {} } };
}

/** An activity made on this device and not sent yet, as Today shows it (its id is its ref until the server has it). */
export function waitingTasks(steps: Step[]): (KeptTask & { waiting: true })[] {
  return steps
    .filter((s) => s.request.path === "/api/v1/Activity")
    .map((s) => {
      const b = s.request.body as Record<string, unknown>;
      return { id: `ref:${String(b.client_ref)}`, subject: b.subject as string, activity_type: (b.activity_type as string) ?? "Task", due_at: (b.due_at as string) ?? null, waiting: true as const };
    });
}

/** Completions waiting for the create they follow to be sent: the ref names the activity until the server gives its id. */
interface Waiting {
  ref: string;
  label: string;
  at: string;
}
const waitingName = () => pendingName(offlineEnv(), "crm", "completions");
const waiting = (store = storage()): Waiting[] => kept<Waiting[]>(waitingName(), store) ?? [];
const setWaiting = (list: Waiting[], store = storage()) => {
  const name = waitingName();
  if (!name || !store) return;
  try {
    if (list.length) store.setItem(name, JSON.stringify(list));
    else store.removeItem(name);
  } catch {
    // Storage the browser refuses: it was never kept.
  }
};

/** Holds a new activity to send; the ref it will be made under, or null when this device cannot keep it. */
export async function holdCreate(values: Record<string, unknown>, label: string, deps?: Deps): Promise<string | null> {
  const ref = crypto.randomUUID();
  return (await box(deps).hold(createStep(values, ref, label))) ? ref : null;
}

/** Holds the tick of an activity: after its create, in the same group, when that is still waiting here. */
export async function holdComplete(target: { id: string }, label: string, deps?: Deps, store = storage()): Promise<boolean> {
  const ref = target.id.startsWith("ref:") ? target.id.slice(4) : null;
  if (!ref) return box(deps).hold(completeStep(target.id, `activity:${target.id}`, label));
  const at = new Date().toISOString();
  const queued = (await box(deps).list()).some((s) => s.key === `crm:activity:${ref}`);
  if (!queued) return false;
  setWaiting([...waiting(store).filter((w) => w.ref !== ref), { ref, label, at }], store);
  return true;
}

/** The id the server gave an activity made under `ref`, or null. */
export async function idOf(ref: string): Promise<string | null> {
  const r = await api.get<{ rows: { id: string }[] }>("/api/v1/Activity", { filters: JSON.stringify({ client_ref: ref }), fields: "id", limit: 1 });
  return r.rows[0]?.id ?? null;
}

export interface Flushed {
  sent: Step[];
  refused: Refused[];
  stopped: boolean;
}

/** A create the server refused with 409 because the activity is there already: an earlier try whose answer was lost, after the server's
 *  receipt of the key had expired, so the same ref came again. The server's body is `{"error": "conflict", "message": "another Activity
 *  already has this Client Ref"}` (a unique key's refusal, `Error::Conflict`): no pointer and no field name for the kit's own rule to
 *  find, and its words follow the workspace's language. The only unique key an Activity has is its ref, so a 409 for a create that
 *  carried one says that; a key used for another request (`Idempotency-Key`) is a different 409 and stays refused. */
export function alreadyMade(r: Refused): boolean {
  const body = r.step.request.body as Record<string, unknown> | null;
  return r.status === 409 && r.step.request.path === "/api/v1/Activity" && typeof body?.client_ref === "string" && !/Idempotency-Key/i.test(r.reason);
}

/** Sends what waits; an activity the server already has counts as sent (and its group goes on at once). */
async function sendAll(b: ReturnType<typeof box>): Promise<Flushed> {
  const out: Flushed = { sent: [], refused: [], stopped: false };
  for (let round = 0; round < 3; round++) {
    const r = await b.send();
    out.sent.push(...r.sent);
    out.stopped = r.stopped || r.outdated;
    let again = false;
    for (const x of r.refused) {
      if (alreadyMade(x) && (await b.discard(x.step.key))) {
        out.sent.push(x.step);
        again = true;
      } else out.refused.push(x);
    }
    if (!again || out.stopped) break;
  }
  return out;
}

/** Sends what waits; then the ticks of activities that were made in that run, which could not be ticked before they had an id. */
export async function flush(deps?: Deps, lookup: (ref: string) => Promise<string | null> = idOf, store = storage()): Promise<Flushed> {
  const b = box(deps);
  const out = await sendAll(b);
  if (out.stopped) return out;
  const open = new Set((await b.list()).concat((await b.refused()).map((r) => r.step)).map((s) => s.key));
  const left: Waiting[] = [];
  let held = 0;
  for (const w of waiting(store)) {
    if (open.has(`crm:activity:${w.ref}`)) {
      left.push(w);
      continue;
    }
    const id = await lookup(w.ref).catch(() => null);
    if (id && (await b.hold(completeStep(id, `activity:${w.ref}`, w.label, w.at)))) held++;
    else left.push(w);
  }
  setWaiting(left, store);
  if (held) {
    const next = await sendAll(b);
    out.sent.push(...next.sent);
    out.refused.push(...next.refused);
    out.stopped = next.stopped;
  }
  return out;
}

/** What the person sees of the outbox: steps still to send, and refused ones with the server's words. */
export async function pending(deps?: Deps): Promise<{ steps: Step[]; refused: Refused[] }> {
  const b = box(deps);
  return { steps: await b.list(), refused: await b.refused() };
}

/** Drops a refused step the person has read, with the steps of its group that were held behind it. */
export async function discardRefused(key: string, deps?: Deps): Promise<boolean> {
  return box(deps).discard(key);
}

/** At start: forgets what the lease no longer covers, then renews it every hour while open. */
export function keepToTheLease(every = 3_600_000): () => void {
  const forget = () => void sweep(offlineEnv(), typeof indexedDB === "undefined" ? undefined : indexedDB);
  forget();
  const timer = setInterval(() => void renewOfflineLease().then(forget), every);
  return () => clearInterval(timer);
}
