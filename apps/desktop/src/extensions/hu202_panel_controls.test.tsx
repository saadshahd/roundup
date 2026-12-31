import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import { routeWebLinks } from "../app/webLinks";
import { mountCentre } from "../testing/centreFixture";
import { agent, event } from "../testing/nodes";

afterEach(cleanup);

let seen = 0;

let dir = "/hum0";

let extension: RailNode;

let notes = "hello";

beforeEach(() => {
  seen += 1;
  dir = `/hum${seen}`;
  notes = "hello";
  extension = { id: `ext:${dir}`, name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };
});

const act = (name: string) => ({ name, args: {} });

const elements = () => ({
  root: { kind: "stack", children: ["pick", "ask", "notes", "name", "bar", "view", "go", "line", "wait"] },
  pick: { kind: "select", label: "Mode", name: "mode", value: "a", options: [{ id: "a", label: "Auto" }, { id: "b", label: "By hand" }], action: act("mode") },
  ask: { kind: "toggle", label: "Ask first", name: "ask", on: false, action: act("sure") },
  notes: { kind: "text-area", label: "Notes", name: "notes", value: notes, action: act("notes") },
  name: { kind: "input", label: "Name", name: "step-1.name", value: "Tidy", action: act("hum.edit") },
  bar: { kind: "progress", done: 2, total: 5, label: "Steps done" },
  view: { kind: "segments", label: "View", value: "", segments: [{ id: "s1", label: "One", action: act("one") }, { id: "s2", label: "Two", action: act("two") }] },
  go: { kind: "button", label: "Go", action: act("go"), off: true, main: true },
  line: { kind: "text", text: "Waits on", quiet: true, error: true, link: { text: "#12", url: "https://github.com/o/r/issues/12" } },
  wait: { kind: "wait-row", title: "Fix the docs", second: "Review asked", count: 3, children: [] },
} satisfies Record<string, Element>);

const shown = (render: string): CurrentPanel => ({ dir, render, panel: { root: "root", elements: elements() } });

const mount = () => mountCentre([extension, agent("a1", "idle", "", { parent: null })], { select: extension.id, prepare: app => {
  app.handlers["panel.read"] = () => shown("r1");
  app.handlers["panel.click"] = () => null;
} });

const notesArea = (): HTMLTextAreaElement => {
  const area = screen.getByRole("textbox", { name: "Notes" });

  if (!(area instanceof HTMLTextAreaElement)) throw new Error("the Notes field is not a text area");

  return area;
};

const clicks = (app: Awaited<ReturnType<typeof mount>>["app"]) => app.calls.filter(call => call.method === "panel.click");

const redraw = (app: Awaited<ReturnType<typeof mount>>["app"], render: string) => {
  app.handlers["panel.read"] = () => shown(render);
  app.emit(event({ name: "panel.changed", data: { dir, render } }));
};

it("hu202_the_new_elements_are_drawn_with_names", async () => {
  await mount();

  await screen.findByRole("combobox", { name: "Mode" });
  screen.getByRole("checkbox", { name: "Ask first" });
  screen.getByRole("textbox", { name: "Notes" });
  screen.getByRole("progressbar", { name: "Steps done" });
  expect(screen.getAllByRole("radio").every(radio => radio.getAttribute("aria-checked") === "false")).toBe(true);
  expect(screen.getByRole("button", { name: "Go" }).getAttribute("aria-disabled")).toBe("true");
});

it("hu202_button_text_and_wait_row_gain_their_fields", async () => {
  const { app } = await mount();

  fireEvent.click(await screen.findByRole("button", { name: "Go" }));
  expect(clicks(app)).toHaveLength(0);
  expect(document.querySelector(".panel-text")?.hasAttribute("data-error")).toBe(true);
  expect(document.querySelector(".panel-text")?.hasAttribute("data-quiet")).toBe(true);
  await screen.findByText("Review asked");
  screen.getByText("3");
  expect(document.querySelector(".panel-wait .panel-icon")).toBeNull();
});

it("hu202_one_link_in_text_opens_in_the_browser", async () => {
  const opened: unknown[] = [];
  const stop = routeWebLinks(document, { openTarget: async target => { opened.push(target); } });

  await mount();
  fireEvent.click(await screen.findByRole("link", { name: "#12" }));
  stop();
  expect(opened).toEqual([{ kind: "url", url: "https://github.com/o/r/issues/12" }]);
});

it("hu202_a_control_sends_one_click_with_its_value", async () => {
  const { app } = await mount();
  const box = await screen.findByRole("checkbox", { name: "Ask first" });

  fireEvent.click(box);
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]).toMatchObject({ params: { render: "r1", element: "ask", inputs: { ask: "true" } } });
});

it("hu202_a_select_sends_its_choice", async () => {
  const { app } = await mount();

  fireEvent.click(await screen.findByRole("combobox", { name: "Mode" }));
  fireEvent.click(await screen.findByRole("option", { name: "By hand" }));
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]).toMatchObject({ params: { element: "pick", inputs: { mode: "b" } } });
});

it("hu202_a_text_area_sends_on_blur", async () => {
  const { app } = await mount();
  const area = await screen.findByRole("textbox", { name: "Notes" });

  area.focus();
  fireEvent.input(area, { target: { value: "hello there" } });
  expect(clicks(app)).toHaveLength(0);
  area.blur();
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]).toMatchObject({ params: { element: "notes", inputs: { notes: "hello there" } } });
});

it("hu202_a_text_area_refuses_past_8000", async () => {
  const { app } = await mount();
  const area = await screen.findByRole("textbox", { name: "Notes" });

  area.focus();
  fireEvent.input(area, { target: { value: "x".repeat(8001) } });
  expect((await screen.findAllByRole("alert")).length).toBeGreaterThan(0);
  area.blur();
  expect(clicks(app)).toHaveLength(0);
});

it("hu202_typing_focus_and_scroll_survive_a_redraw", async () => {
  const { app } = await mount();
  const area = await screen.findByRole("textbox", { name: "Notes" });

  area.focus();
  fireEvent.input(area, { target: { value: "half written" } });
  notesArea().setSelectionRange(4, 7);
  notes = "hum changed it";
  redraw(app, "r2");
  await waitFor(() => expect(screen.getByRole("textbox", { name: "Notes" })).not.toBe(area));

  const again = notesArea();

  expect(again.value).toBe("half written");
  expect(document.activeElement).toBe(again);
  expect([again.selectionStart, again.selectionEnd]).toEqual([4, 7]);
});

it("hu202_the_next_drawing_wins_after_a_send", async () => {
  const { app } = await mount();
  const area = await screen.findByRole("textbox", { name: "Notes" });

  area.focus();
  fireEvent.input(area, { target: { value: "mine" } });
  area.blur();
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  notes = "hum's word";
  redraw(app, "r2");
  await waitFor(() => expect(notesArea().value).toBe("hum's word"));
});

it("hu202_other_panels_do_not_change", async () => {
  await mountCentre([extension], { select: extension.id, prepare: app => {
    app.handlers["panel.read"] = () => ({ dir, render: "r1", panel: { root: "root", elements: {
      root: { kind: "stack", children: ["w", "t"] },
      w: { kind: "wait-row", icon: "clock", title: "Plain", children: [] },
      t: { kind: "text", text: "Plain text" },
    } } });
  } });
  await screen.findByRole("option", { name: /Plain/ });
  expect(document.querySelector(".panel-wait .panel-icon")).not.toBeNull();
  expect(document.querySelector(".panel-text")?.hasAttribute("data-error")).toBe(false);
  expect(document.querySelector(".panel-control")).toBeNull();
});

it("hu202_a_button_sends_all_fields", async () => {
  const { app } = await mount();
  const live = { ...elements(), go: { kind: "button", label: "Go", action: act("go") } } satisfies Record<string, Element>;

  await screen.findByRole("button", { name: "Go" });
  app.handlers["panel.read"] = () => ({ dir, render: "r2", panel: { root: "root", elements: live } });
  app.emit(event({ name: "panel.changed", data: { dir, render: "r2" } }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Go" }).matches("[aria-disabled]")).toBe(false));
  fireEvent.input(screen.getByRole("textbox", { name: "Notes" }), { target: { value: "typed" } });
  fireEvent.click(screen.getByRole("button", { name: "Go" }));
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]).toMatchObject({ params: { element: "go", inputs: { mode: "a", ask: "false", notes: "typed" } } });
});

it("hu209_a_name_input_with_an_action_sends_on_blur", async () => {
  const { app } = await mount();
  const field = await screen.findByRole("textbox", { name: "Name" });

  field.focus();
  fireEvent.input(field, { target: { value: "Sweep" } });
  expect(clicks(app)).toHaveLength(0);
  field.blur();
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]).toMatchObject({ params: { element: "name", inputs: { "step-1.name": "Sweep" } } });
});

const withSave = () => ({ ...elements(), root: { kind: "stack", children: ["name", "line", "save", "discard"] }, save: { kind: "button", label: "Save", action: act("hum.save-type"), off: true, main: true }, discard: { kind: "button", label: "Discard", action: act("hum.discard") } } satisfies Record<string, Element>);

const mountSave = () => mountCentre([extension, agent("a1", "idle", "", { parent: null })], { select: extension.id, prepare: app => {
  app.handlers["panel.read"] = () => ({ dir, render: "r1", panel: { root: "root", elements: withSave() } });
  app.handlers["panel.click"] = () => null;
} });

const afterEdit = (app: Awaited<ReturnType<typeof mount>>["app"]) => {
  app.handlers["panel.read"] = () => ({ dir, render: "r2", panel: { root: "root", elements: { ...withSave(), name: { ...withSave().name, value: "Sweep" }, save: { ...withSave().save, off: false } } } });
  app.emit(event({ name: "panel.changed", data: { dir, render: "r2" } }));
};

const typeThenPress = async (label: string) => {
  const { app } = await mountSave();
  const field = await screen.findByRole("textbox", { name: "Name" });
  const press = screen.getByRole("button", { name: label });

  field.focus();
  fireEvent.input(field, { target: { value: "Sweep" } });
  field.blur();
  fireEvent.click(press);
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  afterEdit(app);

  return { app };
};

it("hu231_one_mouse_press_on_save_sends_the_edit_and_saves", async () => {
  const { app } = await typeThenPress("Save");

  await waitFor(() => expect(clicks(app)).toHaveLength(2));
  expect(clicks(app)[0]).toMatchObject({ params: { element: "name", inputs: { "step-1.name": "Sweep" } } });
  expect(clicks(app)[1]).toMatchObject({ params: { render: "r2", element: "save" } });
});

it("hu231_keyboard_save_after_typing_saves_once", async () => {
  const { app } = await mountSave();
  const field = await screen.findByRole("textbox", { name: "Name" });

  field.focus();
  fireEvent.input(field, { target: { value: "Sweep" } });
  screen.getByRole("button", { name: "Save" }).focus();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  afterEdit(app);
  await waitFor(() => expect(clicks(app)).toHaveLength(2));
  expect(clicks(app)[1]).toMatchObject({ params: { element: "save" } });
});

it("hu231_discard_after_typing_drops_the_edit", async () => {
  const { app } = await typeThenPress("Discard");

  await waitFor(() => expect(clicks(app)).toHaveLength(2));
  expect(clicks(app)[0]).toMatchObject({ params: { element: "name" } });
  expect(clicks(app)[1]).toMatchObject({ params: { element: "discard" } });
});

it("hu231_save_survives_the_redraw_the_blur_causes", async () => {
  const { app } = await mountSave();
  const field = await screen.findByRole("textbox", { name: "Name" });
  const before = screen.getByRole("button", { name: "Save" });

  field.focus();
  fireEvent.input(field, { target: { value: "Sweep" } });
  field.blur();
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  afterEdit(app);
  await waitFor(() => expect(screen.getByRole("button", { name: "Save" }).hasAttribute("aria-disabled")).toBe(false));
  expect(screen.getByRole("button", { name: "Save" })).toBe(before);
});

const pressQueued = async (reply: () => Promise<null> | null) => {
  const { app } = await mountSave();
  const field = await screen.findByRole("textbox", { name: "Name" });
  const press = screen.getByRole("button", { name: "Save" });

  app.handlers["panel.click"] = reply;
  field.focus();
  fireEvent.input(field, { target: { value: "Sweep" } });
  field.blur();
  fireEvent.click(press);
  await waitFor(() => expect(clicks(app)).toHaveLength(1));

  return app;
};

it("hu232_a_queued_press_is_dropped_when_the_edit_changes_nothing", async () => {
  const app = await pressQueued(() => null);

  app.emit(event({ name: "panel.changed", data: { dir, render: "r1" } }));
  await new Promise(done => setTimeout(done, 30));
  afterEdit(app);
  await waitFor(() => expect(screen.getByRole("button", { name: "Save" }).hasAttribute("aria-disabled")).toBe(false));
  expect(clicks(app)).toHaveLength(1);
});

it("hu232_a_queued_press_runs_once_on_the_edit_render", async () => {
  const app = await pressQueued(() => null);

  afterEdit(app);
  await waitFor(() => expect(clicks(app)).toHaveLength(2));
  app.emit(event({ name: "panel.changed", data: { dir, render: "r2" } }));
  await new Promise(done => setTimeout(done, 30));
  expect(clicks(app)).toHaveLength(2);
});

it("hu232_a_failed_edit_drops_the_queued_press", async () => {
  const app = await pressQueued(() => Promise.reject(new Error("refused")));

  await new Promise(done => setTimeout(done, 30));
  afterEdit(app);
  await waitFor(() => expect(screen.getByRole("button", { name: "Save" }).hasAttribute("aria-disabled")).toBe(false));
  expect(clicks(app)).toHaveLength(1);
});

const earlierRead = async () => {
  let answer: () => void = () => {};

  const app = await pressQueued(() => new Promise<null>(done => { answer = () => done(null); }));

  app.emit(event({ name: "panel.changed", data: { dir, render: "r1" } }));
  await new Promise(done => setTimeout(done, 30));

  return { app, answer };
};

it("hu233_an_earlier_read_with_the_same_render_keeps_the_queued_press", async () => {
  const { app, answer } = await earlierRead();

  answer();
  afterEdit(app);
  await waitFor(() => expect(clicks(app)).toHaveLength(2));
  await new Promise(done => setTimeout(done, 30));
  expect(clicks(app)).toHaveLength(2);
});

it("hu233_an_earlier_read_then_an_unchanged_edit_read_drops_the_press", async () => {
  const { app, answer } = await earlierRead();

  answer();
  await new Promise(done => setTimeout(done, 30));
  app.emit(event({ name: "panel.changed", data: { dir, render: "r1" } }));
  await new Promise(done => setTimeout(done, 30));
  expect(clicks(app)).toHaveLength(1);
  expect(screen.getByRole("button", { name: "Save" }).hasAttribute("aria-disabled")).toBe(false);
});
