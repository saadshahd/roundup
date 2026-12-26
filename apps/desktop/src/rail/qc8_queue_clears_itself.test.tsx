import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { changed, openTabs, path, treeOf } from "../header/stripFixture";
import { copy } from "../header/copy";
import { agent, info } from "../testing/nodes";
import type { RailNode } from "@contracts/agent/RailNode";
import { answerPutAway } from "../testing/putAway";

type Wait = "stop" | "error" | "ask" | "permission";

const KINDS: Wait[] = ["stop", "error", "ask", "permission"];

const ASKS: Wait[] = ["ask", "permission"];

const REPLIES: Wait[] = ["stop", "error"];

const cleared = (wait: Wait) => wait === "stop" || wait === "error";

let revision = 1;

const waiting = (wait: Wait): RailNode => {
  revision += 1;

  const status = wait === "error"
    ? { kind: "error" as const, label: "exit 1", since: revision, finished: "0" }
    : { kind: "needs-you" as const, label: wait === "stop" ? "asks: Ship it?" : "Allow it?", since: revision, finished: "0", waiting: { weight: "quick" as const, stop: wait === "stop", ask: wait === "stop" ? "Ship it?" : "Allow it?" } };

  return agent("a", status.kind, status.label, { terminal_id: "t-a", attempt: "1", status_revision: String(revision), status });
};

const resumed = (): RailNode => {
  revision += 1;

  return agent("a", "working", "resumed", { terminal_id: "t-a", attempt: "1", status_revision: String(revision), status: { kind: "working", label: "resumed", since: revision, finished: "0" } });
};

const idle = (id: string) => agent(id, "working", "busy", { terminal_id: `t-${id}` });

const queued = () => screen.queryByRole("button", { name: /^◉ Next:/ }) !== null;

const card = () => document.querySelector("[data-waiting=\"card\"], [data-waiting=\"pill\"]") !== null;

const toasts = () => [...document.querySelectorAll(".app-toast")].filter(each => !each.textContent?.includes("Could not restore Terminal output")).length;

const row = (id: string): HTMLElement => {
  const found = document.querySelector<HTMLElement>(`[role=treeitem][data-id="${id}"]`);

  if (!found) throw new Error(`no row ${id}`);

  return found;
};

const calls = (app: Awaited<ReturnType<typeof openTabs>>["app"]) => app.of(path("api")).calls;

const front = (on: boolean) => {
  vi.spyOn(document, "hasFocus").mockReturnValue(on);
  fireEvent(window, new Event(on ? "focus" : "blur"));
};

const mount = async (keep = false, nodes: RailNode[] = [idle("a"), idle("b")]) => {
  const opened = await openTabs({ api: nodes }, keep);
  const daemon = opened.app.of(path("api"));

  answerPutAway(daemon);
  daemon.handlers["terminal.list"] = () => [info("t-a", { owner: "a" }), info("t-b", { owner: "b" })];
  daemon.handlers["terminal.snapshot"] = () => ({ data: "", cols: 100, rows: 30, after: 0 });
  daemon.handlers["terminal.resize"] = () => null;

  return opened;
};

const put = async (app: Awaited<ReturnType<typeof mount>>["app"], nodes: RailNode[]) => {
  treeOf(app, "api", nodes);
  await changed(app, "api");
};

const settle = async (queue: boolean, shown: boolean) => {
  const at = new Error().stack?.split("\n")[2]?.match(/:(\d+):\d+\)?$/)?.[1];

  try {
    await waitFor(() => expect(queued()).toBe(queue), { timeout: 1500 });
    expect(card()).toBe(shown);
    expect(toasts()).toBe(0);
  } catch (failure) {
    throw new Error(`line ${at}: ${failure instanceof Error ? failure.message.slice(0, 300) : failure}`);
  }
};

beforeEach(() => {
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
});

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.restoreAllMocks();
});

describe("qc8 one table proves every wait kind against every event", () => {
  it.each(KINDS)("qc8_every_wait_kind_follows_the_owners_table_after_every_event: %s", async (wait) => {
    const quick = cleared(wait);
    const { app } = await mount();

    fireEvent.click(row("b"));

    await put(app, [waiting(wait), idle("b")]);
    await settle(true, false);

    fireEvent.click(screen.getByRole("button", { name: /^◉ Next:/ }));
    await settle(!quick, !quick);

    fireEvent.click(row("b"));
    await settle(!quick, false);

    await put(app, [waiting(wait), idle("b")]);
    await settle(true, false);
    fireEvent.click(row("a"));
    await settle(!quick, !quick);

    await put(app, [idle("a"), idle("b")]);
    await settle(false, false);

    await put(app, [waiting(wait), idle("b")]);
    await settle(!quick, !quick);

    fireEvent.click(row("b"));
    await put(app, [waiting(wait), idle("b")]);
    await settle(true, false);

    const before = calls(app).length;

    fireEvent.click(screen.getByRole("button", { name: copy.settle }));
    await settle(false, false);
    expect(calls(app).slice(before).filter(call => /write|input|key/.test(call.method))).toEqual([]);

    await put(app, [waiting(wait), idle("b")]);
    await settle(true, false);

    await put(app, [idle("b")]);
    await settle(false, false);
  });

  it.each(KINDS)("qc8_a_wait_that_arrives_while_open_or_behind_another_app: %s", async (wait) => {
    const quick = cleared(wait);
    const { app } = await mount();

    fireEvent.click(row("a"));
    await put(app, [waiting(wait), idle("b")]);
    await settle(!quick, !quick);

    await put(app, [idle("a"), idle("b")]);
    await settle(false, false);

    front(false);
    await put(app, [waiting(wait), idle("b")]);
    await settle(true, !quick);

    front(true);
    await settle(!quick, !quick);
  });

  it.each(KINDS)("qc8_a_restart_keeps_queued_items_queued_and_cleared_items_cleared: %s", async (wait) => {
    const quick = cleared(wait);
    const first = await mount();

    fireEvent.click(row("b"));
    const item = waiting(wait);

    await put(first.app, [item, idle("b")]);
    await settle(true, false);

    cleanup();
    await mount(true, [item, idle("b")]);

    fireEvent.click(row("b"));
    await settle(true, false);

    fireEvent.click(row("a"));
    await settle(!quick, !quick);
    fireEvent.click(row("b"));

    if (quick) await waitFor(() => expect(Object.keys(localStorage).some(key => key.startsWith("roundup:dismissed:"))).toBe(true));

    cleanup();
    await mount(true, [item, idle("b")]);
    await settle(!quick, false);
  });

  it.each(ASKS)("qc8 row answer: %s clears with its card", async (wait) => {
    const { app } = await mount();

    fireEvent.click(row("a"));
    await put(app, [waiting(wait), idle("b")]);
    await settle(true, true);

    await put(app, [resumed(), idle("b")]);
    await settle(false, false);
  });

  it.each(ASKS)("qc8 row Esc or No: %s clears with its card, the same status change as row answer", async (wait) => {
    const { app } = await mount();

    fireEvent.click(row("a"));
    await put(app, [waiting(wait), idle("b")]);
    await settle(true, true);

    await put(app, [resumed(), idle("b")]);
    await settle(false, false);
    fireEvent.click(row("b"));
    await settle(false, false);
  });

  it.each(REPLIES)("qc8 row reply elsewhere: %s clears, the same status change as row answer", async (wait) => {
    const { app } = await mount();

    fireEvent.click(row("b"));
    await put(app, [waiting(wait), idle("b")]);
    await settle(true, false);

    await put(app, [resumed(), idle("b")]);
    await settle(false, false);
  });

  it.each(KINDS)("qc8 row stops, fails or asks again: %s after a clear is a new item", async (wait) => {
    const quick = cleared(wait);
    const { app } = await mount();

    fireEvent.click(row("a"));
    await put(app, [waiting(wait), idle("b")]);
    await settle(!quick, !quick);

    await put(app, [resumed(), idle("b")]);
    await settle(false, false);

    await put(app, [waiting(wait), idle("b")]);
    await settle(!quick, !quick);
  });
});
