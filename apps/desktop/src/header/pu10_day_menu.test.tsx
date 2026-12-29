import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { agent } from "../testing/nodes";
import { openTabs, path, tab } from "./stripFixture";

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(20);
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(1024);
  vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(768);
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); });

const labels = (app: Awaited<ReturnType<typeof openTabs>>["app"]) => (app.shownMenus.at(-1)?.items ?? []).map(item => item.label);

const open = (name: string) => fireEvent.contextMenu(tab(name), { clientX: 40, clientY: 10 });

const stopped = (id: string) => agent(id, "done", "x", { terminal_id: null, can_pick_up: true });

describe("pu10 the Project tab offers Call it a day and Pick up", () => {
  it("pu10_the_project_tab_offers_call_it_a_day_while_a_live_agent_is_under_it", async () => {
    const { app } = await openTabs({ api: [agent("a", "working", "x", { can_call_it_a_day: true })], web: [] });

    open("api");
    expect(labels(app)).toEqual(expect.arrayContaining(["Rename", "Alerts", "Close", "Call it a day for 1 Agent"]));
    expect(labels(app)).not.toContain("Pick up 1 stopped Agent");
    await app.closeMenu();

    open("web");
    expect(labels(app)).not.toContain("Call it a day for 1 Agent");
    expect(labels(app)).not.toContain("Pick up 1 stopped Agent");
  });

  it("pu10_the_project_tab_offers_pick_up_while_an_exited_agent_is_under_it", async () => {
    const { app } = await openTabs({ api: [stopped("a")], web: [] });

    open("api");
    expect(labels(app)).toContain("Pick up 1 stopped Agent");
    expect(labels(app)).not.toContain("Call it a day for 1 Agent");
  });

  it("pu10_choosing_an_item_sends_one_call", async () => {
    const { app } = await openTabs({ api: [agent("a", "working", "x", { can_call_it_a_day: true }), stopped("b")], web: [] });
    const daemon = app.of(path("api"));
    const sent = () => daemon.calls.filter(call => call.method === "agent.callItADay" || call.method === "agent.pickUp");

    daemon.handlers["agent.callItADay"] = () => ({ asked: ["a"], kept: [] });
    daemon.handlers["agent.pickUp"] = () => ({ started: [], failed: [] });

    open("api");
    await app.pickMenu("Call it a day for 1 Agent");
    await waitFor(() => expect(sent()).toEqual([{ method: "agent.callItADay", params: { scope: "project" } }]));

    open("api");
    await app.pickMenu("Pick up 1 stopped Agent");
    await waitFor(() => expect(sent().at(-1)).toEqual({ method: "agent.pickUp", params: { id: null, scope: "project", engine: null } }));
    expect(sent()).toHaveLength(2);
    expect(daemon.calls.some(call => /write|input|send/i.test(call.method))).toBe(false);
  });
});
