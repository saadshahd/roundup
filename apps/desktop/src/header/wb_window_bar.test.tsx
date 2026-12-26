import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { RpcError } from "../app/seam";
import { notices } from "../testing/notices";
import { agent } from "../testing/nodes";
import { openTabs, path, projectTablist, tab } from "./stripFixture";

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(20);
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(1024);
  vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(768);
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); });

const ids = (app: Awaited<ReturnType<typeof openTabs>>["app"]) => (app.shownMenus.at(-1)?.items ?? []).map(item => item.id);

const open = (name: string) => fireEvent.contextMenu(tab(name), { clientX: 40, clientY: 10 });

const stopped = (id: string) => agent(id, "done", "x", { terminal_id: null, can_pick_up: true });

const grouped = (app: Awaited<ReturnType<typeof openTabs>>["app"]) => {
  const items = app.shownMenus.at(-1)?.items ?? [];

  return [...new Set(items.map(item => item.group))].map(group => items.filter(item => item.group === group).map(item => item.label));
};

describe("wb1 the tabs", () => {
  it("wb1_a_tabs_name_comes_first_and_its_mark_follows", async () => {
    await openTabs({ api: [agent("x", "needs-you", "x")], web: [] });

    const [first, second] = [...tab("api").children];

    expect(first?.querySelector(".tab-mark")).toBeNull();
    expect(second?.querySelector(".tab-mark")?.getAttribute("aria-label")).toBeTruthy();
  });

  it("wb1_a_mark_hidden_past_an_edge_shows_an_arrow_its_dot_and_a_count_over_one", async () => {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(100);
    vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockReturnValue(300);
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(60);
    vi.spyOn(HTMLElement.prototype, "offsetLeft", "get").mockImplementation(function (this: HTMLElement) {
      return Number(this.dataset.at ?? 0);
    });

    const marked = () => [agent("x", "needs-you", "x")];

    await openTabs({ a: marked(), b: [], c: [], d: marked(), e: marked() });
    document.querySelectorAll<HTMLElement>(".project-tab").forEach((element, at) => (element.dataset.at = String(at * 60)));

    const edge = (side: string) => {
      const shown = document.querySelector(`.strip-edge-${side}`);

      return shown && { icons: shown.querySelectorAll(".icon").length, dots: shown.querySelectorAll(".tab-mark").length, count: shown.textContent?.trim() };
    };

    const scrollTo = (left: number) => {
      Object.defineProperty(projectTablist(), "scrollLeft", { configurable: true, value: left });
      fireEvent.scroll(projectTablist());
    };

    scrollTo(0);
    await waitFor(() => expect(edge("right")).toEqual({ icons: 1, dots: 1, count: "2" }));
    scrollTo(130);
    await waitFor(() => expect(edge("left")).toEqual({ icons: 1, dots: 1, count: "" }));
  });
});

describe("wb4 the Project tab's menu", () => {
  it("wb4_the_menu_orders_items_with_counts_and_omits_what_does_not_apply", async () => {
    const { app } = await openTabs({ a: [agent("l1", "working", "x", { can_call_it_a_day: true }), agent("l2", "working", "y", { can_call_it_a_day: true }), stopped("s1")], b: [], c: [] });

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

  it("wb4_the_menu_reads_in_the_approved_labels_and_separators", async () => {
    const { app } = await openTabs({ a: [], b: [agent("l", "working", "x", { can_call_it_a_day: true }), stopped("s"), stopped("t")], c: [] });

    open("b");
    expect(grouped(app)).toEqual([
      ["Open directory", "Open in editor", "Copy link"],
      ["Rename", "Alerts", "Project settings"],
      ["Pick up 2 stopped Agents", "Call it a day for 1 Agent"],
      ["Close", "Close others", "Close to the left", "Close to the right"],
    ]);
  });

  it("wb4_the_new_items_open_the_folder_the_editor_and_settings_and_show_a_failure", async () => {
    const { app } = await openTabs({ a: [], b: [] });

    open("b");
    await app.pickMenu("Open directory");
    await waitFor(() => expect(app.openedTargets).toEqual([{ kind: "path", path: path("b"), line: null }]));

    open("b");
    await app.pickMenu("Open in editor");
    await waitFor(() => expect(app.editorOpened).toEqual([path("b")]));

    app.editorFailure = new RpcError(-32603, "no editor here");
    open("b");
    await app.pickMenu("Open in editor");
    await waitFor(() => expect(notices("alert")).toHaveLength(1));

    open("b");
    await app.pickMenu("Project settings");
    await screen.findByRole("tab", { name: "Worktrees", selected: true });
  });

  it("wb4_the_menu_opens_by_key_with_the_same_items", async () => {
    const { app } = await openTabs({ a: [], b: [] });

    open("a");
    const byPointer = ids(app);

    await app.closeMenu();
    fireEvent.keyDown(tab("a"), { key: "ContextMenu" });
    expect(ids(app)).toEqual(byPointer);
    await app.closeMenu();

    fireEvent.keyDown(tab("a"), { key: "F10", shiftKey: true });
    expect(app.shownMenus).toHaveLength(3);
    expect(ids(app)).toEqual(byPointer);
  });
});
