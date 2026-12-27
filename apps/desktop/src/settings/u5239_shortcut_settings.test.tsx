import { shortcutLabel, CHORD_ROWS } from "../keys/chords";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { AppSettings } from "./AppSettings";
import { appSettings, saveAppSettings } from "./preferences";
import { createFakeApp } from "../testing/fakeApp";
import { ACTION_ROWS, CHORDS, type ChordName, HELP_ROWS, type Chord } from "../keys/chords";
import { copy } from "./copy";
import { checkRecorded } from "./shortcutRules";
import { ToastHost } from "../testing/toastHost";
import { registerKeys } from "../keys/registry";

afterEach(async () => { cleanup(); vi.restoreAllMocks(); await saveAppSettings({ shortcuts: {}, quickAdd: "alt+meta+KeyT" }); localStorage.clear(); });

const mount = async () => {
  vi.spyOn(Terminal.prototype, "open").mockImplementation(() => {});
  vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => {});

  const app = createFakeApp();

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  const view = within(await screen.findByRole("region", { name: "Settings" }));
  fireEvent.click(view.getByRole("tab", { name: "Shortcuts" }));
  await view.findByRole("button", { name: copy.findKey });

  return { app, view };
};

// SAFETY: every name passed is one of the table's own rows.
const chord = (name: ChordName) => CHORDS[name];

const press = (code: string, mods: KeyboardEventInit) => fireEvent.keyDown(window, { code, key: code.replace(/^Key/, "").toLowerCase(), ...mods });

const rowOf = (view: ReturnType<typeof within>, name: ChordName) => view.getByRole("button", { name: new RegExp(`^${chord(name).what}`) });

const freeTShift = () => saveAppSettings({ quickAdd: "meta+shift+KeyY" });

it("u5239a_one_row_per_named_action_with_its_label_and_keys", async () => {
  const { view } = await mount();
  const labels = [...document.querySelectorAll(".settings-field-caption")].map(node => node.textContent);

  expect(labels).toEqual(ACTION_ROWS.flatMap(row => row.name === "todo.capture" ? [copy.quickAddTodo, copy.quickAddAnywhere] : [row.what]));
  expect(view.getByRole("button", { name: new RegExp(`^${copy.quickAddTodo}`) })).toBeTruthy();
});

it("u5239a_a_new_table_entry_gets_a_row", async () => {
  const added = { name: "test.added", keys: shortcutLabel("meta+Digit9"), what: "Added by a test", presses: [] } satisfies Chord;
  // SAFETY: the table is a readonly view of an array; the test adds and removes one row.
  (ACTION_ROWS as Chord[]).push(added);

  try {
    expect((await mount()).view.getByText(added.what)).toBeTruthy();
  } finally {
    // SAFETY: removes the row pushed above.
    (ACTION_ROWS as Chord[]).pop();
  }
});

it.each([["its table keys", undefined], ["keys of its own", ["Meta+t"]]])("u5239b_a_recorded_key_runs_the_action_at_once_and_after_reload: %s", async (_, chords) => {
  await freeTShift();
  const { view } = await mount();
  const run = vi.fn();

  render(() => {
    registerKeys({ kind: "app" }, [{ action: CHORDS["terminal.new"], ...(chords && { chords }), capture: () => ({ available: () => true, invoke: run }) }]);

    return null;
  });
  const before = chord("terminal.new").presses[0]!;

  fireEvent.click(rowOf(view, "terminal.new"));
  press("KeyT", { metaKey: true, altKey: true });
  await waitFor(() => expect(appSettings().shortcuts).toEqual({ "terminal.new": "alt+meta+KeyT" }));
  await waitFor(() => { press("KeyT", { metaKey: true, altKey: true }); expect(run).toHaveBeenCalledTimes(1); });
  press(before.split("+").at(-1)!, { metaKey: before.includes("meta"), altKey: before.includes("alt"), shiftKey: before.includes("shift"), ctrlKey: before.includes("ctrl") });
  expect(run).toHaveBeenCalledTimes(1);
  expect(chord("terminal.new").presses).toEqual(["alt+meta+KeyT"]);
  expect(HELP_ROWS.find(row => row.what === chord("terminal.new").what)?.keys).toBe("⌥⌘T");
  expect(JSON.parse(localStorage.getItem("roundup:app-settings")!).shortcuts).toEqual({ "terminal.new": "alt+meta+KeyT" });
});

it("u5239b_a_clash_or_reserved_chord_is_refused_naming_the_holder", async () => {
  const { view } = await mount();

  fireEvent.click(rowOf(view, "terminal.new"));
  press("KeyN", { metaKey: true });
  expect(await screen.findByText(copy.chordIs("⌘N", chord("agent.new").what))).toBeTruthy();
  press("KeyQ", { metaKey: true });
  expect(await screen.findByText(copy.chordIs("⌘Q", copy.quitApp))).toBeTruthy();
  press("KeyY", {});
  expect(await screen.findByText(copy.shortcutCommand)).toBeTruthy();
  expect(appSettings().shortcuts).toEqual({});
});

it("u5239b_escape_cancels_and_reset_restores_the_default", async () => {
  await freeTShift();
  const { view } = await mount();

  fireEvent.click(rowOf(view, "terminal.new"));
  press("Escape", {});
  expect(rowOf(view, "terminal.new").getAttribute("aria-pressed")).toBe("false");
  const resets = view.queryAllByRole("button", { name: copy.reset }).length;
  fireEvent.click(rowOf(view, "terminal.new"));
  press("KeyT", { metaKey: true, altKey: true });
  await waitFor(() => expect(view.queryAllByRole("button", { name: copy.reset })).toHaveLength(resets + 1));
  fireEvent.click(view.getAllByRole("button", { name: copy.reset })[0]!);
  await waitFor(() => expect(appSettings().shortcuts).toEqual({}));
  expect(chord("terminal.new").presses).toEqual(["meta+KeyT"]);
});

it.each(["terminal.new", "todo.capture"] as const)("u5239b_escape_closes_settings_right_after_reset: %s", async (name) => {
  await saveAppSettings(name === "todo.capture" ? { quickAdd: "meta+shift+KeyY" } : { shortcuts: { [name]: "alt+meta+KeyJ" }, quickAdd: "alt+meta+KeyT" });
  const { view } = await mount();
  const reset = await view.findByRole("button", { name: copy.reset });
  const find = view.getByRole("button", { name: copy.findKey });

  reset.focus();
  fireEvent.click(reset);
  await waitFor(() => expect(view.queryByRole("button", { name: copy.reset })).toBeNull());
  fireEvent.keyDown(document.activeElement!, { key: "Escape", code: "Escape" });
  await waitFor(() => expect(find.isConnected).toBe(false));
});

it("u5239c_a_pressed_key_names_its_action_or_says_free", async () => {
  const { view } = await mount();

  fireEvent.click(view.getByRole("button", { name: copy.findKey }));
  press("KeyN", { metaKey: true });
  expect(await view.findByText(copy.chordIs("⌘N", chord("agent.new").what))).toBeTruthy();
  fireEvent.click(view.getByRole("button", { name: copy.findKey }));
  press("KeyY", { metaKey: true });
  expect(await view.findByText(copy.chordFree("⌘Y"))).toBeTruthy();
});

it("u5239c_the_lookup_runs_nothing_and_saves_nothing", async () => {
  const { app, view } = await mount();
  const before = JSON.stringify(appSettings());
  const sent = app.calls.length;

  fireEvent.click(view.getByRole("button", { name: copy.findKey }));
  press("KeyN", { metaKey: true });
  await view.findByText(copy.chordIs("⌘N", chord("agent.new").what));
  expect(app.calls.slice(sent)).toEqual([]);
  expect(JSON.stringify(appSettings())).toBe(before);
  fireEvent.click(view.getByRole("button", { name: copy.findKey }));
  press("Escape", {});
  expect(view.getByRole("button", { name: copy.findKey }).getAttribute("aria-pressed")).toBe("false");
});

it("u5239d_a_chord_a_terminal_needs_is_refused", () => {
  for (const [code, mods, label] of [["KeyV", { metaKey: true }, "⌘V"], ["KeyY", { ctrlKey: true }, "⌃Y"], ["KeyY", { altKey: true }, "⌥Y"], ["KeyA", { metaKey: true }, "⌘A"], ["KeyC", { metaKey: true }, "⌘C"], ["KeyX", { metaKey: true }, "⌘X"], ["KeyJ", { ctrlKey: true, metaKey: true }, "⌃⌘J"]] as const) {
    const event = new KeyboardEvent("keydown", { code, key: code.replace(/^Key/, "").toLowerCase(), ...mods });

    expect(checkRecorded("terminal.new", event)).toEqual({ refusal: copy.shortcutTerminal(label) });
  }
});

it("u5239d_any_free_command_chord_is_saved", async () => {
  const { view } = await mount();

  fireEvent.click(rowOf(view, "terminal.new"));
  press("KeyY", { metaKey: true });
  await waitFor(() => expect(appSettings().shortcuts).toEqual({ "terminal.new": "meta+KeyY" }));
  expect(chord("terminal.new").presses).toEqual(["meta+KeyY"]);
});

it("u5239d_the_terminal_sweep_holds_with_overrides", async () => {
  await freeTShift();
  const { view } = await mount();

  fireEvent.click(rowOf(view, "terminal.new"));
  press("KeyT", { metaKey: true, altKey: true });
  await waitFor(() => expect(appSettings().shortcuts["terminal.new"]).toBe("alt+meta+KeyT"));

  const appScope = CHORD_ROWS.filter(row => row.name !== "todo.capture" && !row.inFirstRun && !row.inRail && !row.inTerminals && !row.inShelf && !row.ownsEscape && !row.inEditor).flatMap(row => row.presses);

  expect(appScope).toContain("meta+shift+KeyT");
  expect(appScope).not.toContain("meta+KeyT");
  expect(appScope.filter(each => /ctrl|alt|meta/.test(each) && !/^(meta\+(shift\+)?Key[NTKMZPFGS]|meta\+shift\+Backspace|alt\+meta\+Key[NT]|meta\+shift\+KeyJ|meta\+(Slash|Comma))$/.test(each))).toEqual([]);
});

it("u5239e_the_file_holds_exactly_the_overrides", async () => {
  await freeTShift();
  await saveAppSettings({ shortcuts: { "terminal.new": "alt+meta+KeyT" } });
  const { app, view } = await mount();

  app.chooser.savePath = "/tmp/shortcuts.json";
  const daemon = app.of("/p");
  daemon.handlers["shortcuts.export"] = () => null;
  fireEvent.click(view.getByRole("button", { name: copy.saveToFile }));
  await waitFor(() => expect(daemon.calls.filter(call => call.method === "shortcuts.export")).toEqual([{ method: "shortcuts.export", params: { path: "/tmp/shortcuts.json", keys: { "terminal.new": "alt+meta+KeyT" } } }]));
  expect(app.chooser.suggestedNames).toEqual(["shortcuts.json"]);
});

it("u5239e_cancel_writes_nothing_and_no_override_disables_the_control", async () => {
  const { app, view } = await mount();

  const saveButton = () => view.getByRole("button", { name: copy.saveToFile });

  expect(saveButton().getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(saveButton());
  expect(app.chooser.suggestedNames).toEqual([]);
  await saveAppSettings({ shortcuts: { "terminal.new": "alt+meta+KeyT" } });
  await waitFor(() => expect(saveButton().getAttribute("aria-disabled")).not.toBe("true"));
  app.chooser.savePath = null;
  fireEvent.click(view.getByRole("button", { name: copy.saveToFile }));
  await waitFor(() => expect(app.chooser.suggestedNames).toEqual(["shortcuts.json"]));
  expect(app.of("/p").calls.some(call => call.method === "shortcuts.export")).toBe(false);
});

it("u5239e_a_failed_write_shows_its_cause", async () => {
  await saveAppSettings({ shortcuts: { "terminal.new": "alt+meta+KeyT" } });
  const { app, view } = await mount();

  app.chooser.savePath = "/nope/shortcuts.json";
  app.of("/p").handlers["shortcuts.export"] = () => { throw new Error("cannot export to /nope/shortcuts.json: denied"); };

  fireEvent.click(view.getByRole("button", { name: copy.saveToFile }));
  expect(await screen.findByText(/cannot export to \/nope\/shortcuts.json: denied/)).toBeTruthy();
});
