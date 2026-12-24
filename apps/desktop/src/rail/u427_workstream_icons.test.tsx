import { copy } from "./copy";
import { copy as sharedCopy } from "../sharedCopy";
import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { agent, door, workstream } from "../testing/nodes";
import { chooseAction, mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(cleanup);

describe("u427 a Workstream row's icons", () => {
  it("u427_there_is_no_inside_add_line", async () => {
    const mounted = await mountRail([workstream("g"), agent("a", "idle", "i", { parent: "g" })]);
    mounted.rail.select("a");

    expect(document.querySelector(".rail-adds")).toBeNull();

  });

  it.each([null, { path: "/p/.wt/d", branch: "d", base: "main", adopted: false }])("u427_open_folder_opens_the_doors_directory_%s", async worktree => {
    const mounted = await mountRail([workstream("selected"), door("d", "idle", "i", { worktree })]);
    mounted.rail.select("selected");
    await chooseAction(mounted.app, "d", copy.finder);
    await waitFor(() => expect(mounted.app.openedTargets).toEqual([{ kind: "path", path: worktree ? "/p/.wt/d" : "/p", line: null }]));
    expect(mounted.rail.selected()).toBe("selected");
  });

  it("u427_a_failed_open_shows_one_failure_line", async () => {
    const mounted = await mountRail([workstream("g")]);
    mounted.app.openFailure = new RpcError(-32001, "gone");

    await chooseAction(mounted.app, "g", copy.finder);

    expect((await screen.findByText("gone")).className).toBe("ink");
  });

  it.each([null, { path: "/p/.wt/d", branch: "d", base: "main", adopted: false }])("u427_open_in_editor_sends_the_same_directory_%s", async worktree => {
    const mounted = await mountRail([door("g", "idle", "i", { worktree })]);

    await chooseAction(mounted.app, "g", sharedCopy.editor);

    await waitFor(() => expect(mounted.app.editorOpened).toEqual([worktree ? "/p/.wt/d" : "/p"]));
  });

  it("u429_the_rail_shows_a_missing_editor_in_one_failure_line", async () => {
    const mounted = await mountRail([workstream("g")]);
    mounted.app.editorFailure = new RpcError(-32001, "no code editor found; choose one in Settings");

    await chooseAction(mounted.app, "g", sharedCopy.editor);

    expect(await screen.findAllByText(/no code editor found/)).toHaveLength(1);
  });
});

it("u427_an_unavailable_add_is_omitted_and_calls_nothing", async () => {
  const mounted = await mountRail([workstream("g")], [], () => ({code:1}));

  fireEvent.contextMenu(rowOf("g"));
  expect(mounted.app.menuLabels()).not.toContain("Add");
  await mounted.app.closeMenu();

  expect(railCallsTo(mounted.app, "agent.spawn")).toEqual([]);
});

it("u427_folder_and_editor_are_menu_only", async () => {
  const { app } = await mountRail([door("g", "idle", "ready")]);

  for (const label of [copy.finder, sharedCopy.editor]) {
    expect(within(rowOf("g")).queryByRole("button", { name: label })).toBeNull();
  }

  fireEvent.contextMenu(rowOf("g"));
  const children = app.shownMenus.at(-1)?.items.find(item => item.label === copy.openInMenu)?.children?.map(item => item.label);
  expect(children).toEqual([copy.finder, sharedCopy.editor]);
});
