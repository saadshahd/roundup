import { createEffect, createRoot, flush } from "solid-js";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Terminal } from "@xterm/xterm";
import * as xterm from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { App } from "../App";
import { AppSettings } from "./AppSettings";
import { appSettings, saveAppSettings } from "./preferences";
import { createFakeApp } from "../testing/fakeApp";
import { RpcError } from "../app/seam";
import { CHORDS, HELP_ROWS } from "../keys/chords";
import { copy } from "./copy";
import { DEFAULT_FONT_SIZE } from "../terminal/fontSize";
import { xtermOptions } from "../terminal/emulator";
import { useBrowserStorage } from "../state/storage";
import { ToastHost } from "../testing/toastHost";

beforeEach(() => {
  vi.spyOn(Terminal.prototype, "open").mockImplementation(() => {});
  vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => {});
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); });

const mount = async (fail = false) => {
  const app = createFakeApp();
  app.handlers["models.list"] = () => {
    if (fail) throw new RpcError(-32603, "Model list unavailable; reopen Settings to retry.");

    return { engines: [
      { id: "engine-one", label: "Engine One", models: [{ id: "model-one", label: "Model One" }], efforts: [] },
      { id: "engine-two", label: "Engine Two", models: [{ id: "model-two", label: "Model Two" }], efforts: [] },
    ] };
  };

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });

  return app;
};

const section = async (name: string) => {
  const tab = screen.getByText(name, { selector: '[role="tab"]' });
  fireEvent.click(tab);
  await waitFor(() => expect(tab.getAttribute("aria-selected")).toBe("true"));

  // Wait for the selected page to mount without scanning hidden pages for visibility.
  const panel = await screen.findByLabelText(name, { selector: '[role="tabpanel"]' });
  await waitFor(() => expect(panel.querySelector('[aria-busy="true"]')).toBeNull());

  return within(panel);
};

const select = async (label: string, value: string) => {
  if (label === "Appearance") {
    const panel = await section("Appearance");
    fireEvent.click(panel.getByRole("radio", { name: value }));
    await waitFor(() => expect(appSettings().mode).toBe(value.toLowerCase()));

    return;
  }

  const page = await section("Agents");
  fireEvent.click(page.getByLabelText(label, { selector: "button" }));
  fireEvent.click(await screen.findByRole("option", { name: value }));
};

const pick = async (label: string, value: string) => {
  const page = await section("Agents");
  const trigger = page.getByLabelText(new RegExp(`^${label} `), { selector: "button" });
  fireEvent.click(trigger);
  const list = within(await screen.findByRole("listbox", { name: label }));
  fireEvent.click(await list.findByRole("option", { name: value }));
  await page.findByLabelText(`${label} ${value}`, { selector: "button" });
  await waitFor(() => {
    expect(trigger.textContent).toBe(value);
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
  });
};

const commit = async (label: string, text: string, valid = true) => {
  const page = await section("Terminal");

  if (label === "Font family") {
    fireEvent.click(page.getByLabelText(label, { selector: "button" }));
    fireEvent.click(await screen.findByRole("option", { name: text }));
    await waitFor(() => expect(appSettings().fontFamily).toBe(text));

    return;
  }

  const field = await page.findByLabelText(label, { selector: "input" });
  fireEvent.input(field, { target: { value: text } });
  flush();
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });

  if (valid) await waitFor(() => expect(appSettings()[label === "Font size" ? "fontSize" : "fontFamily"]).toBe(label === "Font size" ? Number(text) : text));
};

it("u3802_changing_the_engine_resets_a_foreign_model", async () => {
  await mount();
  await pick("Engine", "Engine One");
  await pick("Model", "Model One");
  await pick("Engine", "Engine Two");
  expect(appSettings()).toMatchObject({ engine: "engine-two", model: "" });
});

it("u3802_selecting_the_same_engine_keeps_its_model", async () => {
  await mount();
  await pick("Engine", "Engine One");
  await pick("Model", "Model One");
  await pick("Engine", "Engine One");
  expect(appSettings().model).toBe("model-one");
});

it("u3802_the_model_picker_lists_only_the_chosen_engines_models", async () => {
  await mount();
  await pick("Engine", "Engine Two");
  const page = await section("Agents");
  fireEvent.click(page.getByLabelText(/^Model /, { selector: "button" }));
  const list = await screen.findByRole("listbox", { name: "Model" });
  expect(within(list).getAllByRole("option")).toHaveLength(2);
  await pick("Model", "Model Two");
  expect(appSettings()).toMatchObject({ engine: "engine-two", model: "model-two" });
});

it("u3802_a_failed_list_shows_the_message_and_keeps_the_choice", async () => {
  await mount();
  await pick("Engine", "Engine One");
  await pick("Model", "Model One");
  cleanup();
  await mount(true);
  expect(await screen.findByText(/Model list unavailable; reopen Settings to retry/)).toBeTruthy();
  expect(appSettings()).toMatchObject({ engine: "engine-one", model: "model-one" });
  expect(screen.getByRole("button", { name: "Engine Engine One" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Model Model One" })).toBeTruthy();
});

// A number input holds no text that is not a number: a nonnumeric or nonfinite draft reads back empty.
it.each([["300", "300"], ["2", "2"], ["not a number", ""], ["NaN", ""], ["Infinity", ""]])("u3803_a_bad_size_is_refused_and_changes_nothing_%s", async (invalid, shown) => {
  await mount();
  await commit("Font size", "17");
  await commit("Font size", invalid, false);
  expect(await screen.findByText(/Choose a font size from/)).toBeTruthy();
  expect(appSettings().fontSize).toBe(17);
  expect(screen.getByLabelText<HTMLInputElement>("Font size", { selector: "input" }).value).toBe(shown);
});

it("u4547c_settings_choices_do_not_change_the_workstream_prompt", async () => {
  const app = await mount();
  await select("Permission mode", "Plan");
  await pick("Engine", "Engine One");
  await pick("Model", "Model One");
  await commit("Font family", "Menlo");
  await commit("Font size", "16");
  await select("Appearance", "Dark");
  const shortcuts = await section("Shortcuts");
  fireEvent.click(shortcuts.getByLabelText(/^Quick add Todo /, { selector: "button" }));
  fireEvent.keyDown(window, { key: "y", code: "KeyY", ctrlKey: true, shiftKey: true });
  await waitFor(() => expect(appSettings().quickAdd).toBe("ctrl+shift+KeyY"));
  expect(JSON.parse(localStorage.getItem("roundup:app-settings")!)).toMatchObject({ permissionMode: "plan", engine: "engine-one", model: "model-one", fontFamily: "Menlo", fontSize: 16, mode: "dark", quickAdd: "ctrl+shift+KeyY" });
  expect(app.calls.filter(call => ["agent.setModePrompt", "agent.restartMode", "rail.startDoor"].includes(call.method))).toEqual([]);
  cleanup();
  await mount();
  expect(appSettings()).toMatchObject({ permissionMode: "plan", engine: "engine-one", model: "model-one", fontFamily: "Menlo", fontSize: 16, mode: "dark", quickAdd: "ctrl+shift+KeyY" });
  await section("Terminal");
  expect((await screen.findByLabelText<HTMLInputElement>("Font size", { selector: "input" })).value).toBe("16");
});

it("u3806_an_invalid_field_falls_back_alone", async () => {
  localStorage.setItem("roundup:app-settings", JSON.stringify({ fontSize: 1000, lineHeight: 10, letterSpacing: 2, fontWeight: 42, interfaceScale: "bad", focusMarkers: true, mode: "light", fontFamily: "Menlo", permissionMode: "plan", engine: 12, model: "kept", quickAdd: "x" }));
  useBrowserStorage(localStorage);
  await mount();
  expect(appSettings()).toMatchObject({ mode: "light", fontFamily: "Menlo", permissionMode: "plan", engine: "", model: "kept", quickAdd: "alt+meta+KeyT", lineHeight: xtermOptions.lineHeight, letterSpacing: 2, fontWeight: 400, interfaceScale: "default", focusMarkers: true });
  await section("Terminal");
  expect(Number((await screen.findByLabelText<HTMLInputElement>("Font size", { selector: "input" })).value)).toBeLessThan(22);
  cleanup();
  localStorage.setItem("roundup:app-settings", "not JSON");
  useBrowserStorage(localStorage);
  await mount();
  expect(appSettings()).toMatchObject({ mode: "system", permissionMode: "", fontFamily: "", model: "" });
});

it("u3804_a_clashing_chord_is_refused_naming_the_holder", async () => {
  await mount();
  await section("Shortcuts");
  fireEvent.click(screen.getByLabelText(/^Quick add Todo /, { selector: "button" }));
  fireEvent.keyDown(window, { key: "n", code: "KeyN", metaKey: true });
  expect(await screen.findByText(/⌘N is already New Agent/)).toBeTruthy();
  fireEvent.keyDown(window, { key: "q", code: "KeyQ", metaKey: true });
  expect(await screen.findByText(/⌘Q is already Quit roundup/)).toBeTruthy();
  expect(appSettings().quickAdd).toBe("alt+meta+KeyT");
  fireEvent.keyDown(window, { key: "Escape", code: "Escape" });
  expect(screen.getByRole("tab", { name: "Shortcuts" }).getAttribute("aria-selected")).toBe("true");
});

it("u3804_reset_restores_the_default", async () => {
  await saveAppSettings({ quickAdd: "ctrl+KeyY" });
  await mount();
  await section("Shortcuts");
  fireEvent.click(screen.getByRole("button", { name: "Reset" }));
  await waitFor(() => expect(CHORDS["todo.capture"].presses).toEqual(["alt+meta+KeyT"]));
  expect(HELP_ROWS.findLast(row => row.what === copy.captureATodo)?.keys).toBe("⌥⌘T");
});

it.each(["Font size", "Line height", "Letter spacing"].flatMap(label => [[label, "999", "999"], [label, "too big", ""]]))("u3806_unsubmitted_fields_survive_close_and_reload_without_applying %s %s", async (label, typed, shown) => {
  await mount();
  await commit("Font size", "17");
  fireEvent.input(screen.getByLabelText(label, { selector: "input" }), { target: { value: typed } });
  await waitFor(() => expect(JSON.parse(localStorage.getItem("roundup:drafts:app-settings")!).drafts).toContainEqual(expect.objectContaining({ value: expect.objectContaining({ text: shown }) })));
  fireEvent.click(screen.getByRole("button", { name: "← Back" }));
  cleanup();
  await mount();
  await section("Terminal");
  expect((await screen.findByLabelText<HTMLInputElement>(label, { selector: "input" })).value).toBe(shown);
  expect(appSettings().fontSize).toBe(17);
});


it("u4686d_controls_have_labels_and_descriptions", async () => {
  // U11246g: the Model picker shows only once an Engine is chosen.
  await saveAppSettings({ engine: "engine-one" });
  await mount();

  for (const [page, controls] of [
    ["Agents", [["combobox", "Permission mode"], ["button", /^Engine /], ["button", /^Model /]]],
    ["Terminal", [["combobox", "Font family"], ["spinbutton", "Font size"]]],
    ["Shortcuts", [["button", /^Quick add Todo /]]],
    ["Pads", [["radiogroup", "Default width"]]],

  ] as const) {
    const panel = await section(page);

    for (const [role, name] of controls) expect(await panel.findByRole(role, { name, description: /\S/ })).toBeTruthy();
  }
});

it("u4687a_mode_segments_keep_scheme_behavior", async () => {
  await mount();
  await section("Appearance");
  expect(screen.getByRole("radio", { name: "System" }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(screen.getByRole("radio", { name: "Dark" }));
  await waitFor(() => expect(appSettings().mode).toBe("dark"));
});


it("u4687a_family_and_weight_choices_keep_existing_values", async () => {
  await saveAppSettings({ fontFamily: "Uninstalled custom face" });
  await mount();
  await section("Terminal");
  fireEvent.click(screen.getByLabelText("Font family", { selector: "button" }));
  fireEvent.click(await screen.findByRole("option", { name: "Uninstalled custom face" }));
  expect(appSettings().fontFamily).toBe("Uninstalled custom face");
  fireEvent.click(screen.getByRole("radio", { name: "500" }));
  await waitFor(() => expect(appSettings().fontWeight).toBe(500));
});

it("u4687a_interface_scale_is_independent_of_terminal_type", async () => {
  await saveAppSettings({ fontSize: 16, lineHeight: 1.4, letterSpacing: 1, fontWeight: 400 });
  await mount();
  await section("Appearance");
  fireEvent.click(screen.getByRole("radio", { name: "Large" }));
  await waitFor(() => expect(appSettings().interfaceScale).toBe("large"));
  expect(appSettings()).toMatchObject({ fontSize: 16, lineHeight: 1.4, letterSpacing: 1, fontWeight: 400 });
});

it.each([["Line height", "lineHeight", "1", "2"], ["Letter spacing", "letterSpacing", "0", "3"]] as const)(
  "u4687a_numeric_controls_commit_endpoints_and_refuse_invalid_drafts %s", async (label, name, min, max) => {
    await mount();
    await section("Terminal");
    const input = await screen.findByLabelText<HTMLInputElement>(label, { selector: "input" });

    for (const value of [min, max]) {
      fireEvent.input(input, { target: { value } });
      fireEvent.keyDown(input, { key: "Enter" });
      await waitFor(() => expect(appSettings()[name]).toBe(Number(value)));
    }

    for (const [value, shown] of [["", ""], ["not a number", ""], ["NaN", ""], ["Infinity", ""], ["-1", "-1"], ["999", "999"]] as const) {
      fireEvent.input(input, { target: { value: max } });
      fireEvent.keyDown(input, { key: "Enter" });
      await waitFor(() => expect(screen.queryByText(new RegExp(label + " must be"))).toBeNull());
      fireEvent.input(input, { target: { value } });
      fireEvent.keyDown(input, { key: "Enter" });
      expect(await screen.findByText(new RegExp(label + " must be"))).toBeTruthy();
      expect(input.value).toBe(shown);
      expect(appSettings()[name]).toBe(Number(max));
    }
});

it("u4687d_marker_visibility_is_saved_and_shared", async () => {
  await mount();
  await section("Appearance");
  fireEvent.click(screen.getByRole("switch", { name: "Show focus markers" }));
  await waitFor(() => expect(appSettings().focusMarkers).toBe(true));
  cleanup();
  await mount();
  await section("Appearance");
  expect(screen.getByRole("switch", { name: "Show focus markers" }).getAttribute("aria-checked")).toBe("true");
});

it("u4687b_preview_follows_valid_drafts_without_committing", async () => {
  const renderer = vi.spyOn(xterm, "Terminal");
  const app = await mount();
  await section("Terminal");
  const input = await screen.findByLabelText("Line height", { selector: "input" });
  await screen.findByRole("region", { name: "Terminal preview" });
  const preview = renderer.mock.instances.at(-1)!;
  fireEvent.input(input, { target: { value: "1.2" } });
  await waitFor(() => expect(preview.options.lineHeight).toBe(1.2));
  expect(appSettings().lineHeight).toBe(xtermOptions.lineHeight);

  for (const value of ["invalid", "99"]) {
    fireEvent.input(input, { target: { value } });
    flush();
    expect(preview.options.lineHeight).toBe(1.2);
    expect(appSettings().lineHeight).toBe(xtermOptions.lineHeight);
  }

  expect(app.calls.filter(call => call.method.startsWith("terminal.") || call.method === "agent.spawn")).toEqual([]);
});

it("u4687b_preview_never_creates_or_writes_a_terminal", async () => {
  const app = await mount();
  await section("Terminal");
  await screen.findByRole("region", { name: "Terminal preview" });
  fireEvent.click(screen.getByRole("radio", { name: "600" }));
  await waitFor(() => expect(appSettings().fontWeight).toBe(600));
  expect(app.calls.filter(call => call.method.startsWith("terminal.") || call.method === "agent.spawn")).toEqual([]);
  expect(app.outputSubscriptions).toEqual([]);
});

it("u4687c_unfinished_settings_survive_external_changes", async () => {
  await mount();
  await section("Terminal");
  const input = await screen.findByLabelText<HTMLInputElement>("Line height", { selector: "input" });
  fireEvent.input(input, { target: { value: "1.25" } });
  await saveAppSettings({ lineHeight: 1.5 });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(input.value).toBe("1.25");
  expect(appSettings().lineHeight).toBe(1.5);
  expect(screen.getAllByText(/Settings were changed elsewhere/).length).toBeGreaterThan(0);
});

it("u4687c_a_failed_save_keeps_its_revision_and_a_newer_edit", async () => {
  await mount();
  await section("Terminal");
  const input = await screen.findByLabelText<HTMLInputElement>("Line height", { selector: "input" });
  const setItem = Storage.prototype.setItem;
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(function (this: Storage, key, value) {
    if (key === "roundup:app-settings") throw new Error("Cannot save settings; free disk space and retry.");

    return setItem.call(this, key, value);
  });
  fireEvent.input(input, { target: { value: "1.25" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await screen.findByText(/Cannot save settings/);
  // A number field refuses letters (accepted behaviour), so the newer edit is a number.
  fireEvent.input(input, { target: { value: "1.75" } });
  await waitFor(() => {
    const drafts = JSON.parse(localStorage.getItem("roundup:drafts:app-settings")!).drafts;
    expect(drafts).toContainEqual(expect.objectContaining({ status: "failed", value: expect.objectContaining({ text: "1.25" }) }));
    expect(drafts).toContainEqual(expect.objectContaining({ status: "draft", value: expect.objectContaining({ text: "1.75" }) }));
  });
  expect(appSettings().lineHeight).toBe(xtermOptions.lineHeight);
});

it("u4687c_saved_changes_reach_other_project_tabs", async () => {
  await mount();
  const other = createFakeApp();
  render(() => <ToastHost><AppSettings app={other} project={() => "/other"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));

  for (const tab of await screen.findAllByText("Terminal", { selector: '[role="tab"]' })) fireEvent.click(tab);
  const choices = await screen.findAllByRole("radio", { name: "500" });
  fireEvent.click(choices[0]!);
  await waitFor(() => expect(choices.every(choice => choice.getAttribute("aria-checked") === "true")).toBe(true));
  cleanup();
  await mount();
  await section("Terminal");
  expect(screen.getByRole("radio", { name: "500" }).getAttribute("aria-checked")).toBe("true");
});

const portWith = (configure: (press: string | null) => Promise<void>): import("../app/seam").CapturePort => ({
  configure, show: async () => {}, dismiss: async () => {}, publish: async () => {}, act: async () => {},
  onRequested: () => () => {}, onAction: () => () => {}, onState: () => () => {},
});

it("u5205_default_settings_call_configure_with_no_chord_and_cmd_shift_t_opens_quick_add", async () => {
  const app = createFakeApp();
  app.add("/p");
  const configure = vi.fn(async (_press: string | null) => {});
  const port = portWith(configure);
  const show = vi.spyOn(port, "show");
  app.capture = port;
  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} />);
  await waitFor(() => expect(configure).toHaveBeenCalledWith(null));
  expect(configure.mock.calls.filter(([chord]) => chord !== null)).toEqual([]);
  fireEvent.keyDown(window, { key: "T", code: "KeyT", metaKey: true, altKey: true });
  await waitFor(() => expect(show).toHaveBeenCalled());
});

it("u5205_a_mac_wide_chord_calls_configure_and_reset_returns_none", async () => {
  const app = await mount();
  const configure = vi.fn(async (_press: string | null) => {});
  cleanup();
  render(() => <ToastHost><AppSettings app={Object.assign(app, { capture: portWith(configure) })} project={() => "/p"} /></ToastHost>);
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });
  await section("Shortcuts");
  const row = screen.getByLabelText(/^Quick add from any app /, { selector: "button" });
  fireEvent.click(row);
  fireEvent.keyDown(window, { key: "y", code: "KeyY", ctrlKey: true, shiftKey: true });
  await waitFor(() => expect(appSettings().quickAddAnywhere).toBe("ctrl+shift+KeyY"));
  expect(configure).toHaveBeenLastCalledWith("ctrl+shift+KeyY");
  expect(appSettings().quickAdd).toBe("alt+meta+KeyT");
  fireEvent.click(screen.getByRole("button", { name: "Reset" }));
  await waitFor(() => expect(appSettings().quickAddAnywhere).toBe(""));
  expect(configure).toHaveBeenLastCalledWith(null);
  expect(appSettings().quickAdd).toBe("alt+meta+KeyT");
});

it("u6276a_a_save_stores_only_what_differs_from_the_default", async () => {
  const stored = () => JSON.parse(localStorage.getItem("roundup:app-settings")!);

  await saveAppSettings({ fontSize: 15 });
  expect(stored()).toEqual({ fontSize: 15 });
  await saveAppSettings({ mode: "dark" });
  expect(stored()).toEqual({ fontSize: 15, mode: "dark" });
  await saveAppSettings({ mode: "system" });
  expect(stored()).toEqual({ fontSize: 15 });
  await saveAppSettings({ fontSize: DEFAULT_FONT_SIZE });
  expect(stored()).toEqual({});
  expect(appSettings().lineHeight).toBe(xtermOptions.lineHeight);
});

it("u6276a_two_saves_reach_storage_in_order", async () => {
  const writes: string[] = [];
  const setItem = Storage.prototype.setItem;
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(function (this: Storage, key, value) {
    if (key === "roundup:app-settings") writes.push(value);
    setItem.call(this, key, value);
  });

  await Promise.all([saveAppSettings({ fontSize: 15 }), saveAppSettings({ mode: "dark" }), saveAppSettings({ fontSize: 17 })]);
  expect(writes.map(write => JSON.parse(write))).toEqual([{ fontSize: 15 }, { fontSize: 15, mode: "dark" }, { fontSize: 17, mode: "dark" }]);
});

it("u6276a_a_change_reaches_every_open_project_tab", async () => {
  const seen: string[][] = [[], []];

  const dispose = createRoot(dispose => {
    seen.forEach((tab, index) => createEffect(() => appSettings().mode, mode => { tab.push(`${index}:${mode}`); }));

    return dispose;
  });

  flush();
  await saveAppSettings({ mode: "dark" });
  flush();
  dispose();
  expect(seen).toEqual([["0:system", "0:dark"], ["1:system", "1:dark"]]);
});
