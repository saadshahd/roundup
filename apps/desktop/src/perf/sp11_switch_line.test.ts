import { afterEach, expect, it, vi } from "vitest";
import { createRecorder } from "./recorder";
import { createSwitchProbe, SWITCH_PROBE } from "./switch";
import { connectFakeProject } from "../terminal/paneHarness";
import { info, node } from "../testing/nodes";

let stop = () => {};

afterEach(() => {
  stop();
  delete window[SWITCH_PROBE];
  document.body.replaceChildren();
});

const app = () => {
  const clock = { at: 0 };
  const layouts: (() => void)[] = [];
  const probe = createSwitchProbe(() => clock.at, document, () => 0, () => {}, "[data-terminal-frame]", (run) => layouts.push(run), (run) => run());

  document.body.innerHTML = `<section class="bubble" data-bubble="1" hidden></section><section class="bubble" data-bubble="2" hidden></section>`;
  stop = probe.start();

  const at = async (ms: number, run: () => void) => {
    clock.at = ms;
    run();
    await Promise.resolve();
  };

  const enter = (id: string) => {
    document.body.insertAdjacentHTML("beforeend", `<div class="switcher"><input><div class="app-combobox-item" data-highlighted data-value="terminal:${id}"></div></div>`);
    document.querySelector(".switcher input")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    probe.selected();
    document.querySelector(".switcher")?.remove();
  };

  const show = (id: string, painter: HTMLElement) => {
    painter.dataset.terminal = id;

    for (const bubble of document.querySelectorAll<HTMLElement>(".bubble")) bubble.hidden = bubble.dataset.bubble !== id;

    document.querySelector(`[data-bubble="${id}"]`)?.append(painter);
  };

  return { probe, at, enter, show, frame: () => layouts.splice(0).forEach((run) => run()) };
};

const drawing = () => {
  const painter = document.createElement("div");

  painter.innerHTML = `<canvas></canvas><canvas class="xterm-link-layer"></canvas>`;

  return painter;
};

it("sp11_a_step_times_each_part_of_its_own_terminal_from_enter", async () => {
  const { probe, at, enter, show, frame } = app();
  const painter = drawing();

  await at(100, () => enter("1"));
  await at(103, () => probe.mark("asked", "1"));
  await at(104, () => probe.mark("received", "2"));
  await at(105, () => show("1", painter));
  await at(106, () => probe.mark("drawn", "1"));
  await at(110, frame);
  await at(120, () => probe.mark("received", "1"));
  await at(121, () => probe.mark("parsed", "1"));
  await at(122, () => probe.mark("drawn", "1"));
  await at(123, () => painter.toggleAttribute("data-terminal-frame", true));
  await at(130, frame);
  await at(140, () => probe.mark("drawn", "1"));
  await at(200, () => { enter("2"); show("2", drawing()); probe.mark("drawn", "2"); });
  await at(201, () => probe.mark("parsed", "2"));
  await at(202, frame);

  expect(probe.log()[1]?.parts).toEqual({ selected: 0, committed: 0, laid_out: 2, shown: 0, parsed: 1 });
  expect(probe.log()[0]).toEqual({
    value: "terminal:1", outcome: "sample", painter: "made", context: "new",
    parts: { selected: 0, asked: 3, committed: 5, shown: 6, laid_out: 10, received: 20, parsed: 21, drawn: 22, counted: 23, presented: 30 },
  });
});

it("gt65_a_kept_screen_that_missed_nothing_is_drawn_at_its_first_frame", async () => {
  const { app: fake, connected } = await connectFakeProject([node("a")], [info("t-a")]);
  const { probe, at, enter, show, frame } = app();
  const reply = { kind: "contiguous" as const, id: "1", incarnation: "one", from: 5, after: 5, data: "" };

  fake.handlers["terminal.catchUp"] = () => reply;
  window[SWITCH_PROBE] = probe;

  const drawnOf = async (gpu: boolean) => {
    const calls = createRecorder(() => 0, "run", () => null, undefined, gpu ? () => () => { throw new Error("no Terminal is made"); } : undefined).traced(connected.app);

    await at(0, () => { enter("1"); show("1", drawing()); });
    await at(8, () => probe.mark("drawn", "1"));
    await at(9, frame);
    await calls.rpc("terminal.catchUp", { id: "1", incarnation: "one", after: 5 });
    await at(20, () => probe.mark("parsed", "1"));
    await at(30, () => probe.mark("drawn", "1"));
    await at(100, () => enter("2"));
    document.querySelector(".switcher")?.remove();

    return probe.log().at(-2)?.parts;
  };

  expect(await drawnOf(true)).toMatchObject({ shown: 8, drawn: 8, presented: 9, parsed: 20 });
  expect(await drawnOf(false)).toMatchObject({ shown: 8, drawn: 30, parsed: 20 });
});

it("sp11_a_step_names_a_painter_an_earlier_step_showed_and_keeps_a_frame_presented_after_the_next_enter", async () => {
  const { probe, at, enter, show, frame } = app();
  const painter = drawing();

  await at(0, () => { enter("1"); show("1", painter); });
  await at(100, () => { enter("2"); show("2", painter); });
  await at(101, () => probe.mark("received", "1"));
  await at(101, () => probe.mark("drawn", "2"));
  await at(102, frame);
  await at(150, () => probe.mark("parsed", "2"));
  await at(151, () => probe.mark("drawn", "2"));
  await at(200, () => { enter("1"); painter.querySelector("canvas")?.replaceWith(document.createElement("canvas")); show("1", painter); });
  await at(210, frame);

  expect(probe.log().map(({ painter: used, context }) => [used, context])).toEqual([["made", "new"], ["reused", "kept"], ["reused", "new"]]);
  expect(probe.log()[1]?.parts).toEqual({ selected: 0, committed: 0, laid_out: 2, shown: 1, parsed: 50, drawn: 51, presented: 110 });
});

it("sp11_a_step_asks_and_hears_through_the_view_and_through_todays_restore", async () => {
  const { app: fake, connected } = await connectFakeProject([node("a")], [info("t-a")]);
  const { probe, at, enter } = app();
  const calls = createRecorder(() => 0, "run", () => null).traced(connected.app);

  window[SWITCH_PROBE] = probe;
  await at(0, () => enter("1"));

  const parts = vi.spyOn(probe, "mark");

  await calls.selectOutput("t-a", () => {}, {});
  fake.emitBytes("t-a", new Uint8Array([65]));
  await vi.waitFor(() => expect(parts.mock.calls).toEqual([["asked", "t-a"], ["received", "t-a"]]));
  await calls.rpc("terminal.snapshot", { id: "t-a" });
  expect(parts.mock.calls.slice(2)).toEqual([["asked", "t-a"], ["received", "t-a"]]);
});
