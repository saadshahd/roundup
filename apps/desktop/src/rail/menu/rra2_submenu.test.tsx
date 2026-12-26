import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { agent, door, info, terminal, workstream } from "../../testing/nodes";
import { answerQuestion } from "../../shelf/bulkQuestionHarness";
import { mountRail, railCallsTo, rowOf } from "../railFixture";
import { childBands } from "./rraFixture";

afterEach(cleanup);

const open = (id: string) => fireEvent.contextMenu(rowOf(id), { clientX: 120, clientY: 80 });

const tree = () => [door("a", "idle", "ready", { has_conversation: true }), agent("r", "idle", "ready", { parent: "a" }), workstream("b", { order: 1 })];

const settings = [["Alerts: All", "Alerts: Default ✓", "Alerts: Quiet"], ["Phone access ✓", "Skip permissions (YOLO)"]];

describe("rra2 the submenus", () => {
  it.each<[string, string[][]]>([
    ["Add", [["Todo", "Pad", "Terminal"]]],
    ["Open in", [["Finder", "Editor"]]],
    ["Share", [["With someone…"], ["Send to r"]]],
    ["Settings", settings],
  ])("rra2_each_submenu_holds_the_table_items: %s", async (label, expected) => {
    const { app } = await mountRail(tree());

    open("a");

    expect(childBands(app, label)).toEqual(expected);
  });

  it("rra2_each_submenu_holds_the_table_items: Move to", async () => {
    const { app } = await mountRail([...tree(), agent("f", "idle", "ready", { order: 2 })]);

    open("f");

    expect(childBands(app, "Move to")).toEqual([["A Workstream…"]]);
  });

  it("rra2_each_item_dispatches_its_action_of_today: Finder and Editor", async () => {
    const { app } = await mountRail(tree());

    open("a");
    await app.pickMenu("Finder");
    await waitFor(() => expect(app.openedTargets).toEqual([{ kind: "path", path: expect.any(String), line: null }]));
    open("a");
    await app.pickMenu("Editor");

    await waitFor(() => expect(app.editorOpened).toHaveLength(1));
  });

  it("rra2_each_item_dispatches_its_action_of_today: rpc items", async () => {
    const { app } = await mountRail(tree());
    app.handlers["rail.setAlertLevel"] = () => null;
    
    open("a");
    await app.pickMenu("Alerts: Quiet");
    await waitFor(() => expect(railCallsTo(app, "rail.setAlertLevel")).toEqual([{ project: "/project", id: "a", level: "quiet" }]));
  });

  it("rra2_phone_access_check_is_the_turned_round_no_phone_access", async () => {
    const { app } = await mountRail(tree());
    app.handlers["phone.setHidden"] = () => null;

    open("a");
    expect(childBands(app, "Settings")[1]?.[0]).toBe("Phone access ✓");
    await app.pickMenu("Phone access");

    await waitFor(() => expect(railCallsTo(app, "phone.setHidden")).toEqual([{ node: "a", on: true }]));
  });

  it("rra2_yolo_item_restarts_in_the_other_mode", async () => {
    const { app } = await mountRail([agent("a", "working", "busy", { yolo: false, has_conversation: true })]);
    app.handlers["agent.resume"] = () => agent("a", "working", "busy", { yolo: true });

    open("a");
    await app.pickMenu("Skip permissions (YOLO)");

    await waitFor(() => expect(railCallsTo(app, "agent.resume")).toEqual([{ id: "a", mode: "yolo" }]));
  });

  it("rra2_remove_still_asks_and_undoes", async () => {
    const { app } = await mountRail([terminal("a")], [info("live-shell", { owner: "a" })]);
    app.handlers["rail.remove"] = () => null;

    open("a");
    await app.pickMenu("Remove");
    expect(app.questions).toHaveLength(1);
    expect(railCallsTo(app, "rail.remove")).toEqual([]);
    await answerQuestion(true);

    await waitFor(() => expect(railCallsTo(app, "rail.remove")).toEqual([{ id: "a" }]));
  });

  it("rra2_rename_still_edits_in_place", async () => {
    const { app } = await mountRail([agent("a", "idle", "ready")]);

    open("a");
    await app.pickMenu("Rename");

    await waitFor(() => expect(document.activeElement?.tagName).toBe("INPUT"));
  });
});
