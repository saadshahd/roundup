import { cleanup, fireEvent, screen, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { agent } from "../testing/nodes";
import { copy } from "./copy";
import { openTabs, tab } from "./stripFixture";

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(20);
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(1024);
  vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(768);
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); });

const ids = (app: Awaited<ReturnType<typeof openTabs>>["app"]) => (app.shownMenus.at(-1)?.items ?? []).map(item => item.id);

const open = (name: string) => fireEvent.contextMenu(tab(name), { clientX: 40, clientY: 10 });

const stopped = (id: string) => agent(id, "done", "x", { terminal_id: null });

describe("wb4 the Project tab's menu", () => {
  it("wb4_the_menu_orders_items_with_counts_and_omits_what_does_not_apply", async () => {
    const { app } = await openTabs({ a: [agent("l1", "working", "x"), agent("l2", "working", "y"), stopped("s1")], b: [], c: [] });

    open("b");
    expect(ids(app)).toEqual(["folder", "editor", "copy-link", "rename", "alerts", "project-settings", "close", "close-others", "close-left", "close-right"]);
    await app.closeMenu();

    open("a");
    expect(ids(app)).toEqual(["folder", "editor", "copy-link", "rename", "alerts", "project-settings", "pick-up-all", "call-it-a-day-all", "close", "close-others", "close-right"]);
    const labels = app.menuLabels();

    expect(labels).toContain("Pick up 1 stopped Agent");
    expect(labels).toContain("Call it a day for 2 Agents");
    await app.closeMenu();

    open("c");
    expect(ids(app)).not.toContain("close-right");
    expect(ids(app)).toContain("close-left");
  });

  it("wb4_the_menu_opens_by_key_with_the_same_items", async () => {
    const { app } = await openTabs({ a: [], b: [] });

    open("a");
    const byPointer = ids(app);

    await app.closeMenu();
    fireEvent.keyDown(tab("a"), { key: "ContextMenu" });
    expect(ids(app)).toEqual(byPointer);
  });
});

describe("wb2 the queue", () => {
  it("wb2_the_queue_is_one_named_group_with_its_controls_in_order", async () => {
    await openTabs({ a: [agent("q", "needs-you", "Which branch?", { status: { kind: "needs-you", label: "Which branch?", since: 0, finished: "0" } })], b: [] });

    const group = await screen.findByRole("group", { name: "Queue" });

    expect(within(group).getByRole("button", { name: copy.markDone })).toBeTruthy();
    expect(within(group).getByRole("button", { name: copy.moveToLater })).toBeTruthy();
    expect(within(group).queryByRole("button", { name: copy.nextAsk })).toBeNull();
  });
});
