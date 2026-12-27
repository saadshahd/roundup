import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { createSignal, flush, Show } from "solid-js";
import { afterEach, beforeEach, expect, it } from "vitest";
import { openWith } from "../boards/boardsFixture";
import { closeBoard } from "../boards/open";
import { createDrawer } from "../drawer/drawer";
import { DrawerHost } from "../drawer/DrawerHost";
import { AGENT, openShelf, padOf, padShown } from "../pads/padsFixture";
import { markRenamed, RenameMark, RenameShell } from "./RenameShell";

beforeEach(() => document.body.classList.add("window"));

afterEach(() => { closeBoard(); cleanup(); document.body.classList.remove("window"); localStorage.clear(); });

const drawerStates = () => document.body.dataset.drawer?.split(" ").filter(Boolean).sort();

it("sp14_the_drawer_writes_its_states_on_the_window", () => {
  const drawer = createDrawer();
  const view = render(() => <DrawerHost drawer={drawer} reducedMotion={() => true} />);

  expect(drawerStates()).toEqual([]);

  drawer.open(() => <p>file</p>, "key");
  flush();
  expect(drawerStates()).toEqual(expect.arrayContaining(["mounted", "open", "reserve"]));
  expect(drawerStates()).not.toEqual(expect.arrayContaining(["fill"]));
  expect(drawerStates()).not.toEqual(expect.arrayContaining(["maximised"]));

  drawer.size()?.toggle("key");
  flush();
  expect(drawerStates()).toEqual(expect.arrayContaining(["maximised", "open"]));

  drawer.close("key");
  flush();
  expect(drawerStates()).not.toContain("open");

  drawer.open(() => <p>todo</p>, "key", { kind: "todo", project: "/one" });
  flush();
  expect(drawerStates()).toEqual(expect.arrayContaining(["fill", "mounted", "open"]));

  view.unmount();
  expect(drawerStates()).toBeUndefined();
});

it("sp14_the_pad_centre_writes_its_state_on_the_window", async () => {
  await openShelf([{ ...padOf("plan", AGENT), need: { kind: "read", why: "read it", by: AGENT, at: 1 } }], false, false, "/p", { search: false });
  expect(document.body.dataset.padCentre).toBeUndefined();

  const row = document.querySelector<HTMLElement>("[data-pad-need]");

  if (!row) throw new Error("no For you row");
  fireEvent.click(row);
  await padShown();
  expect(document.body.dataset.padCentre).toBe("settled");

  fireEvent.keyDown(document.body, { key: "Escape" });
  await waitFor(() => expect(document.body.dataset.padCentre).toBeUndefined());
});

it("sp14_the_board_centre_writes_its_state_on_the_window", async () => {
  await openWith([]);
  expect(document.body.dataset.boardCentre).toBe("open");

  closeBoard();
  await waitFor(() => expect(document.body.dataset.boardCentre).toBeUndefined());
});

it("sp14_a_rename_marks_the_name_it_sits_in", () => {
  const [renaming, setRenaming] = createSignal(true);
  const view = render(() => <div><Show when={renaming()}><RenameShell changed={false} save={() => {}} /></Show><RenameMark object="a" /></div>);
  const name = view.container.firstElementChild;

  expect(name?.hasAttribute("data-rename-shell")).toBe(true);
  expect(name?.hasAttribute("data-rename-mark")).toBe(false);

  setRenaming(false);
  markRenamed("a");
  flush();
  expect(name?.hasAttribute("data-rename-shell")).toBe(false);
  expect(name?.hasAttribute("data-rename-mark")).toBe(true);

  const mark = name?.querySelector("[data-renamed]");

  if (!mark) throw new Error("no rename mark");
  fireEvent.animationEnd(mark);
  flush();
  expect(name?.hasAttribute("data-rename-mark")).toBe(false);
});
