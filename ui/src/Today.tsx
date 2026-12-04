// What to do next, in order, without opening a list: the person's open activities by when they fall
// due, then the deals and leads that asked to be followed up. Ticking one off is the whole job; the
// server records the contact on its lead. Without a connection it shows what this device kept at the last load (under the
// workspace's lease), and an activity made or ticked off is held in the outbox and sent, once, when the connection is back
// (offline.ts); what the server refuses stays under "Not sent" until the person discards it.

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useCallback, useEffect, useMemo, useState } from "react";
import { Link } from "react-router";
import { api, docPath, errorMessage, formatMoment, t as tr, isolate } from "@ferrum/client";
import { Alert, Badge, Button, Icon, ListSkeleton, StatePanel, toast, useShellTitle } from "@ferrum/kit";
import { useMe } from "@ferrum/records";
import { discardRefused, flush, holdComplete, holdCreate, keepToday, pending, readToday, unreachable, waitingTasks } from "./offline";
import { Problem } from "./states";
import { Tabs } from "./Tabs";
import { today } from "./pipeline";
import { HORIZONS, horizon, type Horizon } from "./timeline";

interface Task {
  id: string;
  subject?: string | null;
  activity_type?: string | null;
  due_at?: string | null;
  opportunity?: string | null;
  lead?: string | null;
  _titles?: Record<string, string>;
  /** Made on this device and not sent yet. */
  waiting?: boolean;
}

interface FollowUp {
  id: string;
  title?: string | null;
  lead_name?: string | null;
  organization_name?: string | null;
  next_follow_up?: string | null;
}

const rows = <T,>(entity: string, query: Record<string, string | number | boolean>) => api.get<{ rows: T[] }>(`/api/v1/${entity}`, query).then((r) => r.rows);

function dueText(due?: string | null) {
  return formatMoment(due, { weekday: "short", day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });
}

function Row({ task, onDone, onSnooze }: { task: Task; onDone: () => void; onSnooze: (days: number) => void }) {
  const about = task.opportunity ? task._titles?.opportunity : task.lead ? task._titles?.lead : null;
  const to = task.opportunity ? `/d/${task.opportunity}` : task.lead ? `/e/Lead/${task.lead}` : `/e/Activity/${task.id}`;
  return (
    <li className="crm-task">
      <button type="button" className="crm-tick" aria-label={tr("Done: {value}", { value: task.subject ?? "activity" })} onClick={onDone}>
        <Icon name="check" size={12} />
      </button>
      <div className="crm-task-body">
        {task.waiting ? <span>{task.subject || task.activity_type || tr("Activity")}</span> : <Link to={to}>{task.subject || task.activity_type || tr("Activity")}</Link>}
        <div className="faint">
          {isolate([task.activity_type, about].filter(Boolean).join(" · "))} {task.waiting && <Badge tone="amber">{tr("Waiting to send")}</Badge>}
        </div>
      </div>
      <time className="faint">{isolate(dueText(task.due_at))}</time>
      <div className="crm-snooze" hidden={task.waiting}>
        <button type="button" className="btn btn-ghost btn-sm" title={tr("Move to tomorrow")} onClick={() => onSnooze(1)}>
          {tr("Tomorrow")}
        </button>
        <button type="button" className="btn btn-ghost btn-sm" title={tr("Move a week on")} onClick={() => onSnooze(7)}>
          {tr("Next week")}
        </button>
      </div>
    </li>
  );
}

export function Today() {
  useShellTitle(tr("Today"));
  const qc = useQueryClient();
  const me = useMe().data;
  // Without a connection the server cannot say who is signed in: the person Today was kept for is.
  const email = me?.user.email ?? readToday()?.email;
  const [text, setText] = useState("");
  const day = today();
  const q = useQuery({
    queryKey: ["crm", "today", email],
    enabled: !!email,
    queryFn: async () => {
      // A device that knows it is offline shows what it kept at once, not after the client's retries (seconds) have failed.
      const kept = typeof navigator !== "undefined" && navigator.onLine === false ? readToday() : null;
      if (kept) return { tasks: kept.tasks as Task[], deals: kept.deals as FollowUp[], leads: kept.leads as FollowUp[], offlineAt: kept.at };
      try {
        const [tasks, deals, leads] = await Promise.all([
          rows<Task>("Activity", { filters: JSON.stringify({ status: "Open", assigned_to: email }), fields: "subject,activity_type,due_at,opportunity,lead", sort: "due_at asc", limit: 200, titles: true }),
          rows<FollowUp>("Opportunity", { filters: JSON.stringify([["status", "=", "Open"], ["assigned_to", "=", email], ["next_follow_up", "<=", day]]), fields: "title,next_follow_up,sales_stage", limit: 50 }),
          rows<FollowUp>("Lead", { filters: JSON.stringify([["assigned_to", "=", email], ["next_follow_up", "<=", day], ["status", "not in", ["Converted", "Lost", "Junk"]]]), fields: "lead_name,organization_name,next_follow_up,phone", limit: 50 }),
        ]);
        // Kept for the next time there is no connection, when the lease lets this device keep it.
        keepToday({ email: email!, tasks, deals, leads });
        return { tasks, deals, leads, offlineAt: null as string | null };
      } catch (e) {
        const kept = unreachable(e) ? readToday() : null;
        if (!kept) throw e;
        return { tasks: kept.tasks as Task[], deals: kept.deals as FollowUp[], leads: kept.leads as FollowUp[], offlineAt: kept.at };
      }
    },
  });
  // What was done here and is not sent yet, and what the server refused of it.
  const held = useQuery({ queryKey: ["crm", "outbox", email], enabled: !!email, queryFn: () => pending() });
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const sync = useCallback(async () => {
    const r = await flush().catch(() => null);
    void held.refetch();
    if (r?.sent.length) void qc.invalidateQueries({ queryKey: ["crm", "today", email] });
    if (r?.refused.length) toast(tr("Something was not accepted: see Not sent"), "error");
  }, [held, qc, email]);
  useEffect(() => {
    if (!email) return;
    void sync();
    const go = () => void sync();
    addEventListener("online", go);
    const timer = setInterval(() => document.visibilityState === "visible" && go(), 60_000);
    return () => {
      removeEventListener("online", go);
      clearInterval(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [email]);
  const key = ["crm", "today", email];
  const groups = useMemo(() => {
    const now = new Date();
    const by = new Map<Horizon, Task[]>();
    const mine = [...waitingTasks(held.data?.steps ?? []), ...(q.data?.tasks ?? [])].filter((x) => !hidden.has(x.id));
    for (const t of mine) {
      const h = horizon(t.due_at, now);
      by.set(h, [...(by.get(h) ?? []), t]);
    }
    return HORIZONS.filter((h) => by.has(h)).map((h) => [h, by.get(h)!] as const);
  }, [q.data, held.data, hidden]);

  const done = async (t: Task) => {
    setHidden((h) => new Set(h).add(t.id));
    // Held with its key and sent at once when there is a connection: once, however often it is sent.
    if (!(await holdComplete({ id: t.id }, tr("Done: {value}", { value: t.subject ?? tr("activity") })))) {
      setHidden((h) => new Set([...h].filter((x) => x !== t.id)));
      toast(tr("This device cannot keep it. Try again when you are online."), "error");
      return;
    }
    await sync();
  };
  const snooze = async (t: Task, days: number) => {
    const at = new Date(t.due_at && new Date(t.due_at) > new Date() ? t.due_at : Date.now());
    at.setDate(at.getDate() + days);
    try {
      await api.patch(docPath("Activity", t.id), { due_at: at.toISOString() });
      void qc.invalidateQueries({ queryKey: key });
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };
  const add = async (e: FormEvent) => {
    e.preventDefault();
    const subject = text.trim();
    if (!subject) return;
    const due = new Date();
    due.setHours(17, 0, 0, 0);
    const ref = await holdCreate({ activity_type: "Task", subject: subject.slice(0, 140), due_at: due.toISOString() }, tr("Task: {value}", { value: subject.slice(0, 60) }));
    if (!ref) {
      toast(tr("This device cannot keep it. Try again when you are online."), "error");
      return;
    }
    setText("");
    await held.refetch();
    await sync();
  };
  const drop = async (stepKey: string) => {
    if (await discardRefused(stepKey)) void held.refetch();
  };

  const nothing = q.data && !q.data.tasks.length && !q.data.deals.length && !q.data.leads.length;
  return (
    <div className="crm-page crm-today">
      <header className="crm-head">
        <div>
          <Tabs />
          <p className="page-sub">{isolate(formatMoment(new Date(), { weekday: "long", day: "numeric", month: "long" }))}</p>
        </div>
      </header>
      <form className="crm-add" onSubmit={add}>
        <Icon name="plus" size={15} />
        <input aria-label={tr("Add a task for today")} placeholder={tr("Add a task for today…")} value={text} onChange={(e) => setText(e.target.value)} />
      </form>
      {q.data?.offlineAt && (
        <Alert tone="warning">{tr("You are offline: this is what was kept on this device at {time}", { time: isolate(formatMoment(q.data.offlineAt, { hour: "numeric", minute: "2-digit", day: "numeric", month: "short" })) })}</Alert>
      )}
      {!!held.data?.refused.length && (
        <section aria-label={tr("Not sent")}>
          <Alert tone="error">
            <strong>{tr("Not sent")}</strong>
            <ul className="crm-tasks">
              {held.data.refused.map((r) => (
                <li key={r.step.key} className="crm-task">
                  <div className="crm-task-body">
                    {isolate(r.step.label)}: {isolate(r.reason)}
                  </div>
                  <Button size="sm" variant="danger" onClick={() => void drop(r.step.key)}>
                    {tr("Discard")}
                  </Button>
                </li>
              ))}
            </ul>
          </Alert>
        </section>
      )}
      {q.error ? (
        <Problem error={q.error} onRetry={() => void q.refetch()} />
      ) : !q.data ? (
        <ListSkeleton rows={5} />
      ) : nothing ? (
        <StatePanel kind="empty" title={tr("Nothing to chase")}>
          {tr("Everything open is taken care of.")}
        </StatePanel>
      ) : (
        <>
          {groups.map(([h, tasks]) => (
            <section key={h} aria-label={isolate(h)}>
              <h2 className="crm-group">
                {isolate(h)} {h === "Overdue" && <Badge tone="red">{tasks.length}</Badge>}
              </h2>
              <ul className="crm-tasks">
                {tasks.map((t) => (
                  <Row key={t.id} task={t} onDone={() => void done(t)} onSnooze={(d) => void snooze(t, d)} />
                ))}
              </ul>
            </section>
          ))}
          {q.data.deals.length + q.data.leads.length > 0 && (
            <section aria-label={tr("To follow up")}>
              <h2 className="crm-group">{tr("To follow up")}</h2>
              <ul className="crm-tasks">
                {q.data.deals.map((d) => (
                  <li key={d.id} className="crm-task">
                    <span className="crm-dot" aria-hidden="true" />
                    <div className="crm-task-body">
                      <Link to={`/d/${d.id}`}>{d.title || tr("Deal")}</Link>
                      <div className="faint">{tr("Deal")}</div>
                    </div>
                    <time className="faint">{isolate(d.next_follow_up ?? "")}</time>
                  </li>
                ))}
                {q.data.leads.map((l) => (
                  <li key={l.id} className="crm-task">
                    <span className="crm-dot" aria-hidden="true" />
                    <div className="crm-task-body">
                      <Link to={`/e/Lead/${l.id}`}>{l.lead_name || l.organization_name || tr("Lead")}</Link>
                      <div className="faint">{tr("Lead")}</div>
                    </div>
                    <time className="faint">{isolate(l.next_follow_up ?? "")}</time>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </div>
  );
}
