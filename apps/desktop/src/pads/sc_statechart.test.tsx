import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createActor, createMachine } from "xstate";
import { AGENT, openPad, openShelf, openWalk, padOf, pressEdit } from "./padsFixture";
import { USER } from "../testing/nodes";
import { copy } from "./copy";
import type { Layout, Statechart, StatechartApi, StepActor } from "./statechartBlock";
import { bundledRenderers, statechartMount, useRenderers } from "./visualKinds";

const actors: StepActor[] = [];

const views: { setViewport: ReturnType<typeof vi.fn>; scaleBy: ReturnType<typeof vi.fn>; update: ReturnType<typeof vi.fn>; destroy: ReturnType<typeof vi.fn> }[] = [];

const asked: string[] = [];

let drawn = { width: 100, height: 100 };

const bounds = vi.fn((box: { x: number; y: number; width: number; height: number }, _width?: number, _height?: number, _min?: number, _max?: number, _padding?: { top: number; bottom: number } | number) => ({ x: box.x, y: box.y, zoom: 1 }));

const stand = () => {
  const view = { setViewport: vi.fn(async () => true), scaleBy: vi.fn(async () => true), update: vi.fn(), destroy: vi.fn() };

  views.push(view);

  return view;
};

// SAFETY: the stand-in answers the calls the block makes, which are `update`, `setViewport`, `scaleBy` and `destroy`.
const panner = stand as never;

// SAFETY: the block reads only x, y and zoom from the viewport.
const viewport = bounds as never;

// SAFETY: "free" is a member of the panner's scroll modes.
const scrollMode = "free" as never;

const api: StatechartApi = {
  createMachine: (config) => {
    // SAFETY: the config is a plain states map with string targets, which `createMachine` accepts.
    const machine = createMachine(config as never);

    return () => {
      const actor = createActor(machine);

      actors.push(actor);

      return actor;
    };
  },
  layout: async (boxes, moves, direction): Promise<Layout> => {
    asked.push(direction ?? "");

    return {
      ...drawn,
      boxes: Object.fromEntries(boxes.map(([id], at) => [id, { x: at * 10, y: 0 }])),
      routes: Object.fromEntries(moves.map(([key]) => [key, [{ x: 0, y: 0 }, { x: 5, y: 5 }]])),
      labels: Object.fromEntries(moves.map(([key]) => [key, { x: 2, y: 2 }])),
    };
  },
  XYPanZoom: panner,
  getViewportForBounds: viewport,
  panOnScrollMode: scrollMode,
};

beforeEach(() => {
  useRenderers({ ...bundledRenderers, statechart: async () => api });
});

afterEach(() => {
  vi.useRealTimers();
  cleanup();
  useRenderers(bundledRenderers);
  actors.length = 0;
  views.length = 0;
  asked.length = 0;
  bounds.mockClear();
  drawn = { width: 100, height: 100 };
});

const chart: Statechart = {
  summary: "While a Pad saves it shows one of four states.",
  writtenBy: "pad-checker",
  rules: [
    { id: "r1", name: "Saved hides nothing", verdict: "broken" },
    { id: "r2", name: "Never stuck", verdict: "holds" },
  ],
  states: [
    { id: "a", label: "Saved", values: { Version: "0" }, breaks: [] },
    { id: "b", label: "Unsaved", values: { Version: "1" }, breaks: [] },
    { id: "c", label: "Far", values: {}, breaks: [] },
    { id: "d", label: "Hidden edit", values: { Version: "2" }, breaks: ["r1"] },
  ],
  start: "a",
  steps: [
    { from: "a", to: "b", label: "you type" },
    { from: "a", to: "b", label: "you type" },
    { from: "b", to: "c", label: "you wait" },
    { from: "c", to: "d", label: "far edit" },
    { from: "a", to: "d", label: "outside edit" },
  ],
  stopped: "The check stopped at one outside edit.",
};

const show = async (value: Statechart, ready = ".statechart-state") => {
  const text = JSON.stringify(value);

  await openShelf([padOf("note", AGENT, `intro\n\n\`\`\`statechart\n${text}\n\`\`\`\n`)]);
  await openPad("note");
  await waitFor(() => expect(document.querySelector(ready)).not.toBeNull());
};

const must = <Item,>(item: Item | null | undefined): Item => {
  if (item === null || item === undefined) throw new Error("expected the element to exist");

  return item;
};

const lit = () => document.querySelector<HTMLElement>(".statechart-state.is-lit")?.dataset.state;

const textOf = (selector: string) => document.querySelector(selector)?.textContent ?? "";

const state = (id: string) => must(document.querySelector<HTMLButtonElement>(`.statechart-state[data-state=${id}]`));

const labelled = (name: string) => must(document.querySelector<HTMLButtonElement>(`.visual-statechart [aria-label="${name}"]`));

const named = (name: string) => [...document.querySelectorAll<HTMLButtonElement>(".visual-statechart button")].find((node) => node.textContent === name);

const inert = (node: HTMLElement) => node.matches("[aria-disabled=true]");

const view = () => must(views.at(-1));

const barShown = () => !must(document.querySelector<HTMLElement>(".statechart-bar")).hidden;

const tick = (ms: number) => vi.advanceTimersByTime(ms);

const ties: Statechart = {
  ...chart,
  states: [...chart.states, { id: "e", label: "Other", values: {}, breaks: [] }],
  steps: [
    { from: "a", to: "b", label: "via b" },
    { from: "a", to: "e", label: "via e" },
    { from: "e", to: "c", label: "from e" },
    { from: "b", to: "c", label: "from b" },
  ],
};

describe("sc statechart block", () => {
  it("sc1_the_block_credits_its_agent_and_claims_no_check", async () => {
    await show(chart);

    expect(textOf(".statechart-credit")).toBe(copy.statechartCredit(chart.writtenBy));
  });

  it("sc2_rule_cards_come_before_the_chart", async () => {
    await show(chart);
    const order = [...must(document.querySelector(".visual-statechart")).children].map((node) => node.className);

    expect(order.indexOf("statechart-summary")).toBeLessThan(order.indexOf("statechart-rules"));
    expect(order.indexOf("statechart-rules")).toBeLessThan(order.indexOf("statechart-chart"));
    expect([...document.querySelectorAll(".statechart-rule")].map((node) => [node.className, node.querySelector(".statechart-verdict")?.textContent, node.querySelector(".statechart-name")?.textContent])).toEqual([
      ["statechart-rule is-broken", copy.statechartBreak, "Saved hides nothing"],
      ["statechart-rule is-holds", copy.statechartHold, "Never stuck"],
    ]);
  });

  it("sc15_the_fit_button_keeps_its_label_and_returns_to_the_fitted_camera", async () => {
    await show(chart);
    const [opened] = view().setViewport.mock.calls[0] ?? [];

    expect(opened).toMatchObject({ zoom: 1 });
    fireEvent.click(labelled(copy.statechartZoomIn));
    expect(view().scaleBy).toHaveBeenCalledTimes(1);
    fireEvent.click(labelled(copy.statechartFit));
    expect(view().setViewport.mock.lastCall?.[0]).toBe(opened);
  });

  it("sc2_the_wheel_is_left_to_the_page", async () => {
    await show(chart);

    expect(view().update).toHaveBeenCalledWith(expect.objectContaining({ zoomOnScroll: false, panOnScroll: false, preventScrolling: false }));
  });

  it.each([
    [100, "360px"],
    [400, "448px"],
    [5000, "520px"],
  ])("sc2_the_viewport_height_is_clamped_to_360_and_520_%i", async (height, expected) => {
    drawn = { width: 100, height };
    await show(chart);

    expect(must(document.querySelector<HTMLElement>(".statechart-chart")).style.height).toBe(expected);
    expect([...new Set(asked)].toSorted()).toEqual(["DOWN", "RIGHT"]);
  });

  it("sc2_steps_between_the_same_two_states_draw_one_line_with_a_row_each", async () => {
    await show({ ...chart, steps: [...chart.steps, { from: "a", to: "b", label: "you save" }] });

    expect(document.querySelectorAll(".statechart-line")).toHaveLength(4);
    expect([...document.querySelectorAll(".statechart-label")].map((label) => [...label.querySelectorAll(".statechart-row")].map((row) => row.textContent))).toEqual([["you type", "you save"], ["you wait"], ["far edit"], ["outside edit"]]);
  });

  it("sc3_a_click_on_a_state_replays_the_shortest_way_to_it", async () => {
    await show(ties);
    expect(barShown()).toBe(false);
    fireEvent.click(state("c"));

    expect(textOf(".statechart-step")).toBe(copy.statechartStep(1, 2, "via b", "Unsaved"));
    expect([...document.querySelectorAll(".statechart-number")].flatMap((node) => (node.textContent ? [node.textContent] : []))).toEqual(["1", "2"]);
    expect([...document.querySelectorAll(".statechart-label.is-on .statechart-row.is-on")].map((row) => row.textContent)).toEqual(["1via b", "2from b"]);
    expect(document.querySelectorAll(".statechart-line.is-on")).toHaveLength(2);
    expect(document.querySelector(".statechart-canvas")?.classList.contains("is-replaying")).toBe(true);
  });

  it("sc3_a_click_on_start_plays_no_step", async () => {
    await show(chart);
    fireEvent.click(state("a"));

    expect(barShown()).toBe(false);
    expect(lit()).toBe("a");
  });

  it("sc3_steps_play_one_per_second_and_the_camera_follows", async () => {
    await show(chart);
    vi.useFakeTimers();
    bounds.mockClear();
    fireEvent.click(state("c"));

    expect(lit()).toBe("b");
    expect(bounds.mock.lastCall?.[0]).toMatchObject({ x: 0 });
    tick(999);
    expect(lit()).toBe("b");
    tick(1);
    expect(lit()).toBe("c");
    expect(textOf(".statechart-step")).toBe(copy.statechartStep(2, 2, "you wait", "Far"));
    expect(bounds.mock.lastCall?.[0]).toMatchObject({ x: 10 });
    tick(1000);
    expect(bounds.mock.lastCall?.[0]).toMatchObject({ x: 0, width: 116 });
    const room = bounds.mock.lastCall?.[5];

    expect(room).toMatchObject({ top: expect.any(Number), bottom: expect.any(Number) });
    expect(Object.assign({ top: 0, bottom: 0 }, room).bottom).toBeGreaterThan(Object.assign({ top: 0, bottom: 0 }, room).top);
  });

  it("sc3_the_step_bar_steps_pauses_and_clears", async () => {
    await show(chart);
    vi.useFakeTimers();
    fireEvent.click(state("c"));
    fireEvent.click(labelled(copy.statechartPause));
    tick(5000);
    expect(lit()).toBe("b");
    expect(labelled(copy.statechartPlay)).toBeDefined();

    fireEvent.click(labelled(copy.statechartForward));
    expect(lit()).toBe("c");
    expect(inert(labelled(copy.statechartForward))).toBe(true);
    fireEvent.click(labelled(copy.back));
    expect(lit()).toBe("b");

    const frame = must(document.querySelector<HTMLElement>(".statechart-chart"));

    fireEvent.keyDown(frame, { key: "ArrowRight" });
    expect(lit()).toBe("c");
    fireEvent.keyDown(frame, { key: "ArrowLeft" });
    expect(lit()).toBe("b");
    fireEvent.keyDown(frame, { key: "Escape" });
    expect(barShown()).toBe(false);
    expect(lit()).toBe("a");
    expect(document.querySelector(".is-on, .is-replaying")).toBeNull();

    fireEvent.click(state("c"));
    fireEvent.click(labelled(copy.statechartClear));
    expect(barShown()).toBe(false);
    expect(view().setViewport.mock.lastCall?.[0]).toBe(view().setViewport.mock.calls[0]?.[0]);
  });

  it("sc3_a_path_that_ends_on_a_breaking_state_names_the_rule_and_outlines_its_card", async () => {
    await show(chart);
    fireEvent.click(state("d"));

    expect(textOf(".statechart-caption")).toBe(copy.statechartBreaks("Saved hides nothing"));
    expect([...document.querySelectorAll(".statechart-rule.is-outlined")].map((card) => card.getAttribute("data-rule"))).toEqual(["r1"]);
  });

  it("sc3_the_machine_is_an_xstate_actor", async () => {
    await show(chart);

    expect(must(actors.at(-1)).getSnapshot().value).toBe("a");
    fireEvent.click(state("b"));
    expect(must(actors.at(-1)).getSnapshot().value).toBe("b");
  });

  it("sc4_a_broken_rule_card_replays_the_break", async () => {
    await show(chart);
    const card = must(document.querySelector<HTMLElement>(".statechart-rule.is-broken"));
    const replay = must(card.querySelector("button"));

    expect(replay.textContent).toBe(copy.statechartReplay);
    expect(replay.dataset.button).toBe("primary");
    expect(document.querySelector(".statechart-rule.is-holds button")).toBeNull();
    fireEvent.click(replay);

    expect(lit()).toBe("d");
    expect(must(actors.at(-1)).getSnapshot().value).toBe("d");
    expect(card.classList.contains("is-outlined")).toBe(true);
  });

  it("sc4_a_breaking_state_is_red_with_a_mark_at_rest", async () => {
    await show(chart);

    expect([...document.querySelectorAll<HTMLElement>(".statechart-state.is-red")].map((node) => node.dataset.state)).toEqual(["d"]);
    expect(state("d").querySelector(".statechart-mark")).not.toBeNull();
    expect(state("d").getAttribute("aria-label")).toBe(copy.statechartStateBreaks("Hidden edit", "Saved hides nothing"));
  });

  it("sc4_replay_the_break_is_disabled_when_no_breaking_state_is_reachable", async () => {
    await show({ ...chart, start: "c", steps: [{ from: "c", to: "b", label: "back" }] });
    const replay = must(named(copy.statechartReplay));

    expect(inert(replay)).toBe(true);
    expect(textOf(".statechart-reason")).toBe(copy.statechartNoBreakReachable);
    fireEvent.click(replay);
    expect(barShown()).toBe(false);
  });

  it("sc4_a_block_whose_rules_all_hold_offers_no_replay", async () => {
    await show({ ...chart, rules: chart.rules.map((rule) => ({ ...rule, verdict: "holds" })), states: chart.states.map((each) => ({ ...each, breaks: [] })) });

    expect(named(copy.statechartReplay)).toBeUndefined();
    expect(document.querySelector(".is-red")).toBeNull();
  });

  it("sc5_details_show_the_lit_states_values_and_where_the_check_stopped", async () => {
    await show(chart);

    expect(textOf(".statechart-details")).toBe("");
    fireEvent.click(must(named("Details")));
    const first = chart.states[0]?.label ?? "";
    const second = chart.states[1]?.label ?? "";

    expect(textOf(".statechart-details")).toContain(first);
    expect(textOf(".statechart-details")).toContain(chart.stopped);
    fireEvent.click(state("b"));
    expect(textOf(".statechart-details")).toContain(second);
    fireEvent.click(must(named("Details")));
    expect(textOf(".statechart-details")).toBe("");
    expect(lit()).toBe("b");
  });

  it.each([
    ["is not JSON", "{nope", /not JSON/],
    ["names a start no state holds", JSON.stringify({ ...chart, start: "zz" }), /"zz"/],
    ["lacks a field", JSON.stringify({ ...chart, stopped: undefined }), /"stopped"/],
  ])("sc6_a_bad_block_%s_shows_its_cause_and_its_source", async (_name, text, cause) => {
    await openShelf([padOf("note", AGENT, `\`\`\`statechart\n${text}\n\`\`\`\n`)]);
    await openPad("note");
    await waitFor(() => expect(document.querySelector(".visual-statechart .visual-error")).not.toBeNull());

    expect(document.querySelectorAll(".visual-statechart .visual-error").length).toBe(1);
    expect(document.querySelector(".visual-statechart .visual-error")?.textContent).toMatch(cause);
    expect(document.querySelector(".visual-statechart pre")?.textContent).toBe(text);
  });

  it("sc7_a_pad_without_a_block_never_loads_the_viewer", async () => {
    let requested = 0;

    useRenderers({ ...bundledRenderers, statechart: async () => { requested += 1;

 return api; } });
    await openShelf([padOf("note", USER, "# Heading\n\n```js\nlet a = 1\n```\n")]);
    await openPad("note");
    await new Promise((done) => setTimeout(done, 20));

    expect(requested).toBe(0);
  });

  it("sc7_a_pad_with_a_block_loads_it_once", async () => {
    let requested = 0;

    useRenderers({ ...bundledRenderers, statechart: async () => { requested += 1;

 return api; } });
    await openShelf([padOf("note", AGENT, `intro\n\n\`\`\`statechart\n${JSON.stringify(chart)}\n\`\`\`\n`)]);
    // PW11: the walk draws the block too; the clause counts the editor's own load.
    await openWalk("note");
    await waitFor(() => expect(requested).toBeGreaterThan(0));
    requested = 0;
    await pressEdit();
    await waitFor(() => expect(requested).toBeGreaterThan(0));
    await new Promise((done) => setTimeout(done, 20));

    expect(requested).toBe(1);
  });

  it("sc1_a_changed_block_renders_after_pad_changed", async () => {
    const { app, state: shelf } = await openShelf([padOf("note", AGENT, "plain")]);

    await openPad("note");
    expect(document.querySelector(".statechart-state")).toBeNull();

    must(shelf.pads[0]).text = `plain\n\n\`\`\`statechart\n${JSON.stringify(chart)}\n\`\`\`\n`;
    app.emit({ actor: AGENT, name: "pad.changed", data: { name: "note" } });

    await waitFor(() => expect(document.querySelector(".statechart-state")).not.toBeNull());
    fireEvent.click(state("b"));
    expect(must(actors.at(-1)).getSnapshot().value).toBe("b");
  });

  it("sc1_replaying_writes_nothing_and_keeps_the_source", async () => {
    await show(chart);
    fireEvent.click(state("b"));
    fireEvent.click(must(named("Details")));

    expect(document.querySelector(".ProseMirror")?.textContent).toContain(JSON.stringify(chart));
  });

  it("sc8_a_failed_layout_shows_its_cause_and_a_click_still_replays", async () => {
    useRenderers({ ...bundledRenderers, statechart: async () => ({ ...api, layout: async () => Promise.reject(new Error("bad graph")) }) });
    await show(chart, ".statechart-chart .visual-error");

    expect(textOf(".statechart-chart .visual-error")).toBe(copy.statechartLayout("bad graph"));
    expect(views).toHaveLength(0);
    fireEvent.click(state("b"));
    expect(must(actors.at(-1)).getSnapshot().value).toBe("b");
    expect(textOf(".statechart-step")).toBe(copy.statechartStep(1, 1, "you type", "Unsaved"));
    expect(document.querySelector(".ProseMirror")?.textContent).toContain(JSON.stringify(chart));
  });

  it("sc13_the_changes_readback_replays_a_click_on_a_state", async () => {
    const host = document.createElement("div");

    document.body.append(host);

    const release = statechartMount((_, label, run) => {
      const node = document.createElement("button");

      node.setAttribute("aria-label", label);
      // listener-owner: the button is dropped with the test's host.
      node.addEventListener("click", run);

      return node;
    })(host, { text: JSON.stringify(chart), readonly: true, replace: () => {} });

    await waitFor(() => expect(host.querySelector(".statechart-state")).not.toBeNull());
    fireEvent.click(must(host.querySelector(".statechart-state[data-state=c]")));
    expect(host.querySelector(".statechart-step")?.textContent).toBe(copy.statechartStep(1, 2, "you type", "Unsaved"));
    expect([...host.querySelectorAll("button")].some((node) => node.textContent === copy.statechartAskWhy)).toBe(false);
    release();
    host.remove();
  });
});
