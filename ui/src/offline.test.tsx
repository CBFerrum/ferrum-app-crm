// @vitest-environment jsdom
// A salesperson's day without a connection (offline.ts, design S13 A1): what Today keeps under the lease and shows when the server
// cannot be reached, nothing kept where the lease forbids it, and a step the server refuses, kept for the person until they
// discard it.

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { createMemoryRouter, RouterProvider } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError, resetBootstrap, type Bootstrap, type OutboxStore, type Refused, type RequestOptions, type Step } from "@ferrum/client";
import { setFrameMode } from "@ferrum/records/frame";
import { discardRefused, flush, holdComplete, keepToday, pending, readToday } from "./offline";
import { CRM_PACKAGES, routes } from "./routes";

const LEASE = { allowed: true, until: "2099-01-01T00:00:00Z", hours: 72, key: "k1", person: "p1" };
const boot = (offline: unknown) =>
  ({ workspace: { id: "w", slug: "acme", name: "Acme", host: "acme.test" }, app: { id: "crm", version: "1.0.0", release: "r1", routes: {}, entry: "crm", title: "CRM", compact: false }, offline, locale: { language: "en" } }) as unknown as Bootstrap;
const install = (offline: unknown) => {
  (globalThis as { __FERRUM_BOOTSTRAP__?: unknown }).__FERRUM_BOOTSTRAP__ = boot(offline);
  resetBootstrap();
};

beforeEach(() => {
  localStorage.clear();
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  (globalThis as { matchMedia?: unknown }).matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
});
afterEach(() => {
  delete (globalThis as { __FERRUM_BOOTSTRAP__?: unknown }).__FERRUM_BOOTSTRAP__;
  resetBootstrap();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** Steps in memory, as the kit's own tests keep them. */
function memory(): OutboxStore {
  const steps = new Map<string, Step>();
  const refused = new Map<string, Refused>();
  return {
    steps: async () => [...steps.values()],
    add: async (s) => void steps.set(s.key, s),
    remove: async (k) => void steps.delete(k),
    refused: async () => [...refused.values()],
    refuse: async (r) => {
      refused.set(r.step.key, r);
      steps.delete(r.step.key);
    },
    unrefuse: async (k, back) => {
      const r = refused.get(k);
      if (!r) return undefined;
      refused.delete(k);
      if (back) steps.set(k, r.step);
      return r;
    },
    putFile: async () => {},
    file: async () => undefined,
  };
}

const tasks = [
  { id: "a1", subject: "Ring Acme", activity_type: "Call", due_at: new Date(Date.now() + 3_600_000).toISOString() },
  { id: "a2", subject: "Send the deck", activity_type: "Task", due_at: new Date(Date.now() + 7_200_000).toISOString() },
  { id: "a3", subject: "Far off", activity_type: "Task", due_at: new Date(Date.now() + 30 * 86_400_000).toISOString() },
];
const kept = { email: "asha@acme.test", tasks, deals: [], leads: [] };

describe("a salesperson's day without a connection", () => {
  it("a_complete_refused_by_its_condition_is_kept_for_the_person", async () => {
    install(LEASE);
    const store = memory();
    const calls: string[] = [];
    const request = async <T,>(path: string, init: RequestOptions = {}): Promise<T> => {
      if (path === "/api/shell/version") return { app: "crm", version: "1.0.0", release: "r1" } as T;
      calls.push(`${init.method} ${path}`);
      // Someone completed it meanwhile: the action's condition no longer holds.
      throw new ApiError(409, "condition", "It is not open any more");
    };
    const deps = { store, request };
    expect(await holdComplete({ id: "a1" }, "Done: Ring Acme", deps)).toBe(true);
    await flush(deps, async () => null, localStorage);
    let now = await pending(deps);
    expect(now.steps).toEqual([]);
    expect(now.refused.map((r) => [r.step.key, r.reason, r.status])).toEqual([["crm:complete:a1", "It is not open any more", 409]]);
    expect(calls).toEqual(["POST /api/v1/Activity/a1/actions/complete"]);
    // Not tried again by itself.
    await flush(deps, async () => null, localStorage);
    expect(calls).toHaveLength(1);
    // Gone when the person discards it.
    expect(await discardRefused("crm:complete:a1", deps)).toBe(true);
    now = await pending(deps);
    expect([now.steps, now.refused]).toEqual([[], []]);
  });

  it("nothing_is_kept_when_the_lease_forbids", () => {
    for (const lease of [null, { ...LEASE, allowed: false }, { ...LEASE, until: "2020-01-01T00:00:00Z" }]) {
      install(lease);
      expect(keepToday(kept)).toBe(false);
      expect(readToday()).toBeNull();
      const names = Object.keys(localStorage).filter((k) => k.includes(".crm."));
      expect(names, `nothing of CRM's under ${JSON.stringify(lease)}`).toEqual([]);
    }
  });

  it("today_opens_from_the_lease_offline", async () => {
    install(LEASE);
    expect(keepToday(kept)).toBe(true);
    expect(readToday()?.tasks.map((t) => t.id)).toEqual(["a1", "a2"]);
    expect(readToday()?.tasks.map((t) => t.id)).not.toContain("a3");
    // No connection at all: the device knows it, and every read fails as the browser fails it.
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(new TypeError("Failed to fetch"))));
    setFrameMode("app", CRM_PACKAGES);
    const host = document.createElement("div");
    document.body.append(host);
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const router = createMemoryRouter(routes, { initialEntries: ["/today"] });
    const root = createRoot(host);
    await act(async () => {
      root.render(
        <QueryClientProvider client={qc}>
          <RouterProvider router={router} />
        </QueryClientProvider>,
      );
    });
    for (let i = 0; i < 40; i++) await act(async () => void (await new Promise((r) => setTimeout(r, 25))));
    const text = host.textContent ?? "";
    await act(async () => root.unmount());
    host.remove();
    expect(text).toContain("You are offline: this is what was kept on this device at");
    expect(text).toContain("Ring Acme");
    expect(text).toContain("Send the deck");
    expect(text).not.toContain("Far off");
  });
});
