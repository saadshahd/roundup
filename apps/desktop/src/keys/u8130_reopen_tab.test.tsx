import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { createRoot, flush } from "solid-js";
import { makeEventListener } from "@solid-primitives/event-listener";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { openTabs, path, projectTabs } from "../header/stripFixture";
import { createProjectsState } from "../state/projects";
import { createFakeApp } from "../testing/fakeApp";
import { agent } from "../testing/nodes";
import { CHORDS, HELP_ROWS } from "./chords";
import { endLeader } from "./registry";
import { appSettings, saveAppSettings } from "../settings/preferences";
import { checkRecorded } from "../settings/shortcutRules";

afterEach(() => { cleanup(); endLeader(); localStorage.clear(); });

const names = () => projectTabs().map(tab => tab.textContent ?? "");

const stateOf = async (...open: string[]) => {
  const app = createFakeApp();

  for (const name of open) app.add(path(name));

  const state = createRoot(() => createProjectsState(app));

  await waitFor(() => expect(state.loaded()).toBe(true));

  return { app, state };
};

const paths = (state: Awaited<ReturnType<typeof stateOf>>["state"]) => state.tabs().map(tab => tab.project.path);

it("u8130a_the_chord_reopens_the_last_closed_tab_at_its_index_and_selects_it", async () => {
  const { app, state } = await stateOf("a", "b", "c", "d");

  await state.close(path("b"));
  state.select(path("d"));
  const opens: string[] = [];

  const open = app.openProject;

  app.openProject = async target => {
    opens.push(target);

    return open(target);
  };

  await state.reopenClosed();

  expect(opens).toEqual([path("b")]);
  expect(paths(state)).toEqual([path("a"), path("b"), path("c"), path("d")]);
  expect(state.active()).toBe(path("b"));
});

it("u8130a_the_chord_writes_nothing_to_a_terminal", async () => {
  await openTabs({ api: [agent("a1", "idle", "x")] });
  const terminal = document.body.appendChild(document.createElement("textarea"));
  const reached: Event[] = [];

  terminal.className = "xterm-helper-textarea";
  makeEventListener(terminal, "keydown", press => reached.push(press));
  terminal.focus();

  const press = new KeyboardEvent("keydown", { code: "KeyT", key: "t", metaKey: true, shiftKey: true, bubbles: true, cancelable: true });

  terminal.dispatchEvent(press);
  flush();

  expect(press.defaultPrevented).toBe(true);
  expect(reached).toEqual([]);
  terminal.remove();
});

it("u8130a_the_chord_does_nothing_under_a_modal_layer", async () => {
  const { app } = await openTabs({ a: [], b: [] });

  await app.closeProject(path("b"));
  // SAFETY: openTabs leaves a focused element in the document.
  const focused = document.activeElement as Element;

  fireEvent.keyDown(focused, { code: "Slash", key: "?", shiftKey: true });
  await waitFor(() => expect(document.querySelector(".help")).not.toBeNull());
  const before = names();

  fireEvent.keyDown(focused, { code: "KeyT", key: "t", metaKey: true, shiftKey: true });
  flush();

  expect(names()).toEqual(before);
});

it("u8130b_repeated_presses_walk_back_through_every_closed_tab", async () => {
  const { state } = await stateOf("a", "b", "c", "d");

  await state.close(path("a"));
  await state.close(path("c"));
  await state.close(path("d"));
  expect(paths(state)).toEqual([path("b")]);

  await state.reopenClosed();
  expect(paths(state)).toEqual([path("b"), path("d")]);
  expect(state.active()).toBe(path("d"));

  await state.reopenClosed();
  expect(paths(state)).toEqual([path("b"), path("c"), path("d")]);
  expect(state.active()).toBe(path("c"));

  await state.reopenClosed();
  expect(paths(state)).toEqual([path("a"), path("b"), path("c"), path("d")]);
  expect(state.active()).toBe(path("a"));
});

it("u8130b_an_empty_list_makes_no_call", async () => {
  const { app, state } = await stateOf("a", "b");
  let calls = 0;

  const open = app.openProject;

  app.openProject = async target => {
    calls++;

    return open(target);
  };

  state.select(path("a"));
  await state.reopenClosed();

  expect(calls).toBe(0);
  expect(state.active()).toBe(path("a"));
  expect(paths(state)).toEqual([path("a"), path("b")]);
});

it("u8130b_a_project_already_open_is_skipped", async () => {
  const { state } = await stateOf("a", "b", "c");

  await state.close(path("a"));
  await state.close(path("c"));
  await state.open(path("c"));
  expect(paths(state)).toEqual([path("b"), path("c")]);

  await state.reopenClosed();

  expect(paths(state)).toEqual([path("a"), path("b"), path("c")]);

  await state.close(path("a"));
  await state.close(path("b"));
  await state.open(path("a"));
  await state.close(path("a"));
  await state.reopenClosed();
  expect(paths(state)).toEqual([path("c"), path("a")]);
  await state.reopenClosed();
  expect(paths(state)).toEqual([path("b"), path("c"), path("a")]);
});

it("u8130b_a_failed_open_shows_the_cause_and_leaves_the_list", async () => {
  const { app, state } = await stateOf("a", "b", "c");

  await state.close(path("b"));
  await state.close(path("c"));
  app.opened.failure = new RpcError(-32000, "folder is gone");

  await state.reopenClosed();
  expect(state.failure()).toContain("folder is gone");
  expect(paths(state)).toEqual([path("a")]);

  app.opened.failure = null;
  await state.reopenClosed();
  expect(paths(state)).toEqual([path("a"), path("b")]);
});

it("u8130c_quick_add_defaults_to_option_cmd_t_and_a_saved_chord_is_kept", async () => {
  expect(appSettings().quickAdd).toBe("alt+meta+KeyT");
  expect(CHORDS["todo.capture"].presses).toEqual(["alt+meta+KeyT"]);

  await saveAppSettings({ quickAdd: "meta+shift+KeyY" });
  expect(CHORDS["todo.capture"].presses).toEqual(["meta+shift+KeyY"]);

  await saveAppSettings({ quickAdd: "alt+meta+KeyT" });
});

it("u8130c_cmd_shift_t_is_refused_for_quick_add_naming_the_holder", () => {
  const event = new KeyboardEvent("keydown", { code: "KeyT", key: "T", metaKey: true, shiftKey: true });

  expect(checkRecorded("todo.capture", event)).toEqual({ refusal: expect.stringContaining("⇧⌘T is Reopen closed tab") });
});

it("u8130c_help_lists_reopen_and_the_moved_quick_add_key", () => {
  expect(HELP_ROWS.find(row => row.what === "Reopen closed tab")?.keys).toBe("⇧⌘T");
  expect(HELP_ROWS.findLast(row => row.what === CHORDS["todo.capture"].what)?.keys).toBe("⌥⌘T");
});
