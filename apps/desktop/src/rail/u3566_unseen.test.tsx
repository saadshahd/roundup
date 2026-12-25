import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { agent, door, event, workstream } from "../testing/nodes";
import { openTabs, renderTabs, path, tab } from "../header/stripFixture";
import type { FakeApp } from "../testing/fakeApp";

let focused = true;

beforeEach(() => {
  focused = true;
  vi.spyOn(document, "hasFocus").mockImplementation(() => focused);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const row = (id: string) => document.querySelector<HTMLElement>(`[role=treeitem][data-id="${id}"]`)!;

const unread = (element: HTMLElement) => within(element).queryByRole("img", { name: "Unread result" }) !== null;

const finish = (app: FakeApp, project: string, id: string, revision: number, kind: "idle" | "done" | "working" | "needs-you", finished: string) =>
  app.of(path(project)).emit(event({ name: "agent.status", data: { id, attempt: "1", status_revision: String(revision), status: { kind, label: kind, since: revision, finished } } }));

const blur = () => {
  focused = false;
  window.dispatchEvent(new Event("blur"));
};

const refocus = () => {
  focused = true;
  window.dispatchEvent(new Event("focus"));
};

describe("u3566 a finish waits to be read", () => {
  it("u3566a_unselected_finish_is_unseen_until_selected", async () => {
    const { app } = await openTabs({ api: [agent("a", "idle", "x"), agent("b", "working", "x")] });

    fireEvent.click(row("a"));
    finish(app, "api", "b", 2, "idle", "1");

    await waitFor(() => expect(unread(row("b"))).toBe(true));
    expect(unread(row("a"))).toBe(false);

    fireEvent.click(row("b"));

    await waitFor(() => expect(unread(row("b"))).toBe(false));
  });

  it("rrt5_the_dot_shows_in_every_state", async () => {
    const { app } = await openTabs({ api: [agent("a", "idle", "x"), agent("b", "working", "x")] });

    fireEvent.click(row("a"));
    finish(app, "api", "b", 2, "idle", "1");
    await waitFor(() => expect(unread(row("b"))).toBe(true));

    fireEvent.pointerEnter(row("b"));
    expect(unread(row("b"))).toBe(true);
    fireEvent.mouseDown(row("b"));
    expect(unread(row("b"))).toBe(true);
    row("b").focus();
    expect(unread(row("b"))).toBe(true);
    fireEvent.pointerLeave(row("b"));
    expect(unread(row("b"))).toBe(true);
  });

  it("u3566a_only_unviewed_finishes_wait", async () => {
    const { app } = await openTabs({ api: [agent("a", "working", "x"), agent("b", "working", "x")] });

    fireEvent.click(row("a"));
    finish(app, "api", "a", 2, "idle", "1");
    await waitFor(() => expect(row("a").textContent).toContain("a"));
    expect(unread(row("a"))).toBe(false);

    blur();
    finish(app, "api", "a", 3, "working", "1");
    finish(app, "api", "a", 4, "done", "2");
    await waitFor(() => expect(unread(row("a"))).toBe(true));

    finish(app, "api", "a", 5, "working", "2");
    expect(unread(row("a"))).toBe(true);

    refocus();
    await waitFor(() => expect(unread(row("a"))).toBe(false));

    finish(app, "api", "b", 2, "needs-you", "0");
    finish(app, "api", "b", 3, "needs-you", "0");
    await waitFor(() => expect(row("b").getAttribute("data-kind")).toBe("needs-you"));
    expect(unread(row("b"))).toBe(false);
  });

  it("u3566a_navigation_without_opening_keeps_unseen", async () => {
    const { app } = await openTabs({ api: [agent("a", "idle", "x"), agent("b", "working", "x")], web: [agent("c", "idle", "x")] });

    fireEvent.click(tab("api"));
    await waitFor(() => expect(row("a")).not.toBeNull());
    fireEvent.click(row("a"));
    finish(app, "api", "b", 2, "idle", "1");
    await waitFor(() => expect(unread(row("b"))).toBe(true));

    fireEvent.click(tab("web"));
    fireEvent.click(tab("api"));
    fireEvent.mouseOver(row("b"));

    await waitFor(() => expect(row("a").getAttribute("aria-selected")).toBe("true"));
    expect(unread(row("b"))).toBe(true);
  });
});

describe("u3566b summaries retain every unread child", () => {
  it("u3566b_summaries_follow_their_unseen_agents", async () => {
    const { app } = await openTabs({
      api: [
        door("w1", "working", "x"), agent("a", "idle", "x", { parent: "w1" }), agent("b", "working", "x", { parent: "w1" }),
        door("w2", "working", "x"), agent("c", "idle", "x", { parent: "w2" }),
      ],
      web: [agent("a", "working", "x")],
    });

    fireEvent.click(tab("api"));
    await waitFor(() => expect(row("w2")).not.toBeNull());
    fireEvent.click(within(row("w2")).getByRole("button", { name: /^(Expand|Show \d+ Agents?)$/ }));
    await waitFor(() => expect(row("c")).not.toBeNull());
    fireEvent.click(row("c"));
    finish(app, "api", "w1", 2, "idle", "1");
    finish(app, "web", "a", 2, "idle", "1");
    await waitFor(() => expect(unread(row("w1"))).toBe(true));
    expect(unread(tab("web"))).toBe(false);
    expect(unread(tab("api"))).toBe(false);

    await waitFor(() => expect(unread(row("w1"))).toBe(true));
    expect(unread(row("w2"))).toBe(false);

    finish(app, "api", "w2", 2, "idle", "1");
    await waitFor(() => expect(unread(row("w2"))).toBe(true));
  });

  it("u3566b_unseen_is_separate_from_attention", async () => {
    const { app } = await openTabs({ api: [agent("a", "idle", "x"), agent("b", "working", "x"), agent("n", "needs-you", "x")] });

    fireEvent.click(row("a"));
    finish(app, "api", "b", 2, "idle", "1");
    await waitFor(() => expect(unread(row("b"))).toBe(true));

    expect(app.badges.at(-1)).toBe(1);
    expect(screen.queryAllByRole("img", { name: "Unread result" }).length).toBeGreaterThan(0);
  });
});

describe("u5153a only attention marks a Project tab", () => {
  const mark = (name: string) => tab(name).querySelector(".tab-mark")?.getAttribute("aria-label") ?? null;

  it("u5153a_tabs_follow_attention_not_unread_finishes", async () => {
    const { app } = await openTabs({
      api: [agent("a", "working", "x"), agent("b", "working", "x")],
      web: [agent("n", "needs-you", "x"), agent("e", "error", "x")],
    });

    finish(app, "api", "a", 2, "idle", "1");
    finish(app, "api", "b", 2, "idle", "1");
    fireEvent.click(tab("api"));
    await waitFor(() => expect(unread(row("a")) && unread(row("b"))).toBe(true));
    expect(unread(tab("api"))).toBe(false);
    expect(mark("api")).toBeNull();
    expect(mark("web")).toBe("Error");

    finish(app, "web", "e", 2, "idle", "1");
    await waitFor(() => expect(mark("web")).toBe("Needs you"));
  });
});

describe("u3566c reload keeps seen state and finds missed finishes", () => {
  it("u3566c_reload_reconciles_finishes_with_seen_state", async () => {
    const first = await openTabs({ api: [agent("a", "idle", "x"), agent("b", "working", "x"), agent("c", "working", "x")] });

    fireEvent.click(row("a"));
    finish(first.app, "api", "b", 2, "idle", "1");
    finish(first.app, "api", "c", 2, "idle", "1");
    await waitFor(() => expect(unread(row("c"))).toBe(true));
    fireEvent.click(row("c"));
    await waitFor(() => expect(unread(row("c"))).toBe(false));
    fireEvent.click(row("a"));
    await waitFor(() => expect(row("a").getAttribute("aria-selected")).toBe("true"));
    await waitFor(() => {
      expect(JSON.parse(localStorage.getItem(`roundup:unseen:${path("api")}`)!)).toEqual({ a: "0", b: "0", c: "1" });
      expect(JSON.parse(localStorage.getItem(`roundup:rail:${path("api")}`)!).selected).toBe("a");
    });
    cleanup();

    await openTabs({ api: [agent("a", "idle", "x", { status: { kind: "idle", label: "idle", since: 5, finished: "1" } }), agent("b", "working", "x", { status: { kind: "working", label: "w", since: 5, finished: "2" } }), agent("c", "idle", "x", { status: { kind: "idle", label: "idle", since: 5, finished: "2" } })] }, true);

    await waitFor(() => expect(unread(row("b"))).toBe(true));
    expect(unread(row("c"))).toBe(true);
    expect(unread(row("a"))).toBe(false);
  });

  it("u3566c_no_record_baselines_history", async () => {
    await openTabs({ api: [agent("a", "idle", "x", { status: { kind: "idle", label: "idle", since: 5, finished: "4" } })] });

    expect(unread(row("a"))).toBe(false);
  });
});


it.each([1, 2])("u5541_first_read_failure_keeps_gap_publications_unread (%s rejected reads)", async rejectedReads => {
  let now = 1_000;
  const { app } = renderTabs({ api: [agent("h", "idle", "history"), agent("b", "idle", "resting"), agent("other", "idle", "resting")] }, false, () => now);
  const daemon = app.of(path("api"));

  const records: import("@contracts/deliverable/Deliverable").Deliverable[] = [{
    project: "api-key", id: "history", maker: { kind: "agent", id: "h", parent: null }, maker_name: "h", home: null, title: "Historical result", published_at: 500,
    target: { kind: "external", url: "https://github.com/saadshahd/roundup/issues/5508", availability: "not-checked" },
  }];

  let failedRead = 1;
  daemon.handlers["deliverable.list"] = () => {
    if (failedRead) throw new Error(`Publication read ${failedRead} failed`);

    return [...records];
  };

  await waitFor(() => expect(tab("api").getAttribute("aria-busy")).toBe("false"));
  fireEvent.click(row("other"));
  await screen.findByText("Publication read 1 failed");
  now = 2_000;
  records.push({
    project: "api-key", id: "gap", maker: { kind: "agent", id: "b", parent: null }, maker_name: "b", home: null, title: "Gap result", published_at: Date.now(),
    target: { kind: "external", url: "https://github.com/saadshahd/roundup/issues/5541", availability: "not-checked" },
  });

  for (let read = 2; read <= rejectedReads; read++) {
    failedRead = read;
    daemon.emit(event({ name: "deliverable.changed" }));
    await screen.findByText(`Publication read ${read} failed`);
    now += 1_000;
  }

  failedRead = 0;
  daemon.emit(event({ name: "deliverable.changed" }));
  await waitFor(() => expect(app.menuBar?.entries.flatMap(entry => entry.action?.kind === "agent" ? [entry.action] : [])).toEqual([
    { kind: "agent", path: path("api"), agent: "b" },
  ]));
  expect(app.menuBar?.mark).toBe("ready");
  expect(row("other").getAttribute("aria-selected")).toBe("true");
});
