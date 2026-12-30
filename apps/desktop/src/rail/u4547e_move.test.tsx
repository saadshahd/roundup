import { openTabs, path } from "../header/stripFixture";
import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, info, mode, workstream } from "../testing/nodes";
import { RpcError } from "../app/seam";
import { mountRail, railCallsTo, rowOf, chooseAction, settled } from "./railFixture";
import { fakeEmulators } from "../terminal/paneHarness";
import { captureActions } from "../keys/registry";

afterEach(() => { cleanup(); localStorage.clear(); });

const tree = () => [workstream("Research"), mode("Review", "Review changes"), agent("nested", "idle", "", { parent: "Review" }), agent("free", "working", "live")];

it.each(["menu", "key"])("u4547e_menu_and_key_move_to_workstream_%s", async entry => {
    const parent = "Research";
    const nodes = tree();
    const emulators = fakeEmulators();
    const m = await mountRail(nodes, [info("t-free", { owner: "free" })], undefined, undefined, { pane: emulators.factory });
    m.rail.select("free");
    const terminal = await screen.findByText("t-free");
    m.app.handlers["rail.move"] = params => {
      nodes.splice(nodes.findIndex(node => node.id === "free"), 1, { ...nodes.find(node => node.id === "free")!, parent: params.parent, order: params.index });
      m.app.emit({ actor: { kind: "user", id: "you", parent: null }, name: "rail.changed" });

      return null;
    };

    const row = rowOf("free");
    row.focus();

    if (entry === "menu") await chooseAction(m.app, "free", "A Workstream…");
    else fireEvent.keyDown(row, { key: "m", code: "KeyM" });
    const input = await screen.findByRole("combobox");
    expect(screen.getAllByRole("option").map(option => option.textContent)).toEqual(["Research"]);
    fireEvent.input(input, { target: { value: parent } });
    await settled();
    fireEvent.click(screen.getByRole("option", { name: parent }));
    await m.rail.settled();
    await waitFor(() => expect(railCallsTo(m.app, "rail.move")).toEqual([{ id: "free", parent, index: 0 }]));
    expect(m.rail.selected()).toBe("free");
    await waitFor(() => expect(document.activeElement).toBe(rowOf("free")));
    await waitFor(() => expect(m.rail.nodes.find(node => node.id === "free")).toMatchObject({ parent, terminal_id: "t-free", attempt: "1", status: { kind: "working", label: "live" } }));
    expect(await screen.findByText("t-free")).toBe(terminal);
    expect(document.querySelectorAll('.rail-row[data-id="free"]')).toHaveLength(1);
    expect(railCallsTo(m.app, "agent.spawn")).toEqual([]);
    expect(captureActions(rowOf("Research")).some(a => a.keys === "M" && a.available())).toBe(false);
    cleanup();
});

it("u4547e_failed_or_cancelled_move_keeps_the_original_home", async () => {
  const m = await mountRail(tree());

  const open = async () => {
    const row = rowOf("free"); row.focus();
    fireEvent.keyDown(row, { key: "m", code: "KeyM" });

    return screen.findByRole("combobox");
  };

  const input = await open();
  fireEvent.keyDown(input, { key: "Escape", code: "Escape" });
  await waitFor(() => expect(document.activeElement).toBe(rowOf("free")));
  expect(railCallsTo(m.app, "rail.move")).toEqual([]);
  m.app.handlers["rail.move"] = () => { throw new RpcError(-32003, "Move refused. Reopen the destination, then retry."); };

  await open();
  fireEvent.click(screen.getByRole("option", { name: "Research" }));
  await screen.findByText("Move refused. Reopen the destination, then retry.");
  await waitFor(() => expect(document.activeElement).toBe(rowOf("free")));
  expect(m.rail.nodes.find(node => node.id === "free")?.parent).toBeNull();
  m.app.handlers["rail.move"] = () => null;
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(railCallsTo(m.app, "rail.move")).toEqual([{ id: "free", parent: "Research", index: 0 }, { id: "free", parent: "Research", index: 0 }]));
});

it("u4547e_move_key_uses_the_focused_rail_scope", async () => {
  const { app } = await openTabs({ p: tree() });
  const daemon = app.of(path("p"));
  rowOf("free").focus();
  fireEvent.keyDown(rowOf("free"), { key: "m", code: "KeyM" });
  const input = await screen.findByRole("combobox");
  fireEvent.keyDown(input, { key: "Escape", code: "Escape" });
  await waitFor(() => expect(document.activeElement).toBe(rowOf("free")));
  fireEvent.keyDown(document.body, { key: "/", code: "Slash", metaKey: true });
  const ask = await screen.findByRole("textbox", { name: "Ask" });
  ask.focus();
  expect(fireEvent.keyDown(ask, { key: "m", code: "KeyM" })).toBe(true);
  expect(railCallsTo(daemon, "rail.move")).toEqual([]);
});

it("u4547e_a_mode_row_is_never_announced_draggable_or_disabled", async () => {
  await mountRail(tree(), []);
  await settled();
  const row = rowOf("Review");

  expect(document.querySelectorAll("[aria-roledescription]").length).toBeGreaterThan(0);
  expect(row.getAttribute("aria-roledescription")).toBeNull();
  expect(row.getAttribute("aria-disabled")).toBeNull();
});
