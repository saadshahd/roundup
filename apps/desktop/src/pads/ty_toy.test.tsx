import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { mountAskBar, input } from "../ask/askFixture";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import { message } from "../testing/centreFixture";
import PadRichEditor from "./PadRichEditor";
import type { PadEditorHandle } from "./PadRichEditor";
import { bundledRenderers, useRenderers } from "./visualKinds";
import { copy } from "./copy";
import { motionOf, readToy, useToyAnimator } from "./toyBlock";

const motion = { animate: vi.fn() };

Range.prototype.getClientRects ??= () => document.body.getClientRects();

Range.prototype.getBoundingClientRect ??= () => new DOMRect();

beforeEach(() => {
  useRenderers(bundledRenderers);
  motion.animate.mockClear();
  // SAFETY: a spy stands in for the animation `animate` returns; the block never reads it.
  useToyAnimator(motion.animate as never);
});

afterEach(cleanup);

const TITLE = "save retries";

const THEN = "then: shows one save toast";

const then = "shows one save toast";

const SPIN = "model: spin";

const titleOf = (block: string) => {
  const read = readToy(block.split("\n").slice(1, -2).join("\n"));

  return "error" in read ? "" : read.title;
};

const HOSTILE = "<img src=x onerror=window.hit=1>";

const toy = (...lines: string[]) => `\`\`\`\`\`toy\n${lines.join("\n")}\n\`\`\`\`\`\n`;

const retry = (agent: string | null = "docs") => toy(...(agent ? [`agent: ${agent}`] : []), "model: retry", `title: ${TITLE}`, "attempts: 4 | 1..8", "wait: 600 ms | 50..2000 step 50", "backoff: double | fixed, double", THEN);

const mountPad = async (source: string) => {
  const mounted = await mountAskBar();

  mounted.app.handlers["message.send"] = (params) => message(1, { to: params.to, body: params.body });
  const writes = { change: 0, text: 0 };
  let editor: PadEditorHandle | undefined;

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}>
    <PadRichEditor item="pad" label="Body" source={{ name: "Plan", home: null }} text={`before\n\n${source}\nafter\n`} readonly={false} autofocus={false} onChange={() => { writes.change++; }} onText={() => { writes.text++; }} onBlur={() => {}} onReady={(ready) => { editor = ready; }} />
  </ConnectedProjectContext></ToastHost>);
  await waitFor(() => expect(editor).toBeDefined());

  if (!editor) throw new Error("no editor");
  await waitFor(() => expect(document.querySelector(".visual-toy, .visual-pick")).not.toBeNull());

  return { ...mounted, writes, editor, source: `before\n\n${source}\nafter\n` };
};

const consequence = () => document.querySelector(".toy-consequence")?.textContent;

const thumb = (name: string) => {
  const found = document.querySelector<HTMLInputElement>(`input[type=range][aria-label="${name}"]`);

  if (!found) throw new Error(`no slider ${name}`);

  return found;
};

const use = () => document.querySelector<HTMLElement>(".toy-use") ?? document.body;

const sent = (app: { calls: { method: string; params: unknown }[] }) => app.calls.filter((call) => call.method === "message.send").map((call) => call.params);

it("ty1_a_toy_block_draws_its_title_controls_and_button_in_order", async () => {
  await mountPad(retry());

  expect(document.querySelector(".toy-title")?.textContent).toBe(titleOf(retry()));
  expect([...document.querySelectorAll(".toy-name")].map((each) => each.textContent)).toEqual(["attempts", "wait"]);
  expect(document.querySelector("[role=radiogroup], .app-segments")).not.toBeNull();
  expect(document.querySelector(".toy-use")?.textContent).toBe(copy.toyUse);
  expect(consequence()).toBe(copy.toyRetry(4, "4.2 s", then));
});

it("ty1_a_bad_block_shows_its_source_and_one_error", async () => {
  const cases: [string[], string][] = [
    [["model: spin", "title: x"], "spin"],
    [["model: retry", "title: x", "attempts: 4 | 1..8"], "wait"],
    [["model: retry", "title: x", "attempts: 9 | 1..8", "wait: 5 | 1..9"], "outside 1..8"],
    [["model: retry", "title: x", "attempts: 4 | 1..8", "wait: 5 | 1..9", "backoff: slow | fixed, double"], "slow"],
    [["model: limit", "title: x", "limit: 5 | 1..9", "samples: a, b", "of: runs"], "samples"],
  ];

  for (const [lines, said] of cases) expect(readToy(lines.join("\n"))).toEqual({ error: expect.stringContaining(said) });
  await mountPad(toy(SPIN, "title: x"));
  expect(document.querySelectorAll(".visual-toy .visual-error")).toHaveLength(1);
  expect(document.querySelector(".visual-toy pre")).not.toBeNull();
  expect(document.querySelector(".toy-use")).toBeNull();
});

it("ty1_agent_text_in_a_title_or_choice_runs_nothing", async () => {
  const hostile = toy("model: retry", `title: ${HOSTILE}`, "attempts: 4 | 1..8", "wait: 100 | 50..2000", "mood: <b>x</b> | <b>x</b>, fixed", "then: <script>window.hit=1</script>");

  await mountPad(hostile);

  expect(document.querySelector(".toy-title")?.textContent).toBe(titleOf(hostile));
  expect(document.querySelector(".visual-toy img, .visual-toy script, .visual-toy b")).toBeNull();
  expect("hit" in window).toBe(false);
});

it("ty1_dragging_writes_nothing_and_the_source_stays_byte_exact", async () => {
  const { writes, editor, source } = await mountPad(retry());

  fireEvent.keyDown(thumb("attempts"), { key: "ArrowRight" });
  fireEvent.keyUp(thumb("attempts"), { key: "ArrowRight" });
  fireEvent.click(use());
  expect(writes).toEqual({ change: 0, text: 0 });
  expect(editor.getText()).toBe(source);
});

it("ty2_a_key_on_a_slider_changes_the_retry_total", async () => {
  await mountPad(retry(null));
  const before = consequence();

  fireEvent.keyDown(thumb("attempts"), { key: "ArrowRight" });
  await waitFor(() => expect(consequence()).not.toBe(before));
  expect(consequence()).toBe(copy.toyRetry(5, "9.0 s", then));
  fireEvent.keyDown(thumb("attempts"), { key: "PageUp" });
  await waitFor(() => expect(consequence()).toBe(copy.toyRetry(8, "76.2 s", then)));
});

it("ty2_a_limit_counts_the_samples_past_it_and_says_all_fit_when_none_is", async () => {
  await mountPad(toy("model: limit", "title: timeout", "limit: 10 s | 1..30", "samples: 3, 8, 11, 20", "of: runs", "then: the save gives up"));

  expect(consequence()).toBe(copy.toyLimit(2, 4, "runs", "the save gives up"));
  expect(document.querySelectorAll(".toy-dot.is-over")).toHaveLength(2);
  fireEvent.keyDown(thumb("limit"), { key: "End" });
  await waitFor(() => expect(consequence()).toBe(copy.toyLimit(0, 4, "runs", "the save gives up")));
});

it("ty2_a_motion_toy_reads_its_ninety_percent_time_and_overshoot", async () => {
  const lines = (easing: string) => ["model: motion", "title: tick", "duration: 400 | 100..1000", `easing: ${easing} | out, todo, pop, linear`];

  await mountPad(toy(...lines("linear")));
  expect(/^90% there by 360 ms, done at 400 ms$/.test(consequence() ?? "")).toBe(true);
  cleanup();

  for (const easing of ["pop", "out"]) {
    const read = motionOf(easing, 400);

    cleanup();
    await mountPad(toy(...lines(easing)));
    expect(consequence()?.startsWith(`90% there by ${Math.round(read.ninety)} ms, done at 400 ms`)).toBe(true);
    expect(consequence()?.includes(" · overshoots ")).toBe(easing === "pop");
    expect(read.overshoot > 0).toBe(easing === "pop");
  }
});

it("ty2_a_choice_changes_the_consequence", async () => {
  await mountPad(retry());
  fireEvent.click(document.querySelector<HTMLElement>("[aria-label=fixed]") ?? document.body);
  await waitFor(() => expect(consequence()).toBe(copy.toyRetry(4, "1.8 s", then)));
});

it("ty2_the_ball_plays_on_release_alone_and_jumps_under_reduced_motion", async () => {
  vi.useFakeTimers();

  try {
    await mountPad(toy("model: motion", "title: tick", "duration: 400 | 100..1000", "easing: out | out, pop, linear"));
    vi.advanceTimersByTime(10_000);
    expect(motion.animate).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBeLessThanOrEqual(2);
    fireEvent.keyDown(thumb("duration"), { key: "ArrowRight" });
    expect(motion.animate).not.toHaveBeenCalled();
    fireEvent.keyUp(thumb("duration"), { key: "ArrowRight" });
    expect(motion.animate).toHaveBeenCalledTimes(1);
    fireEvent.click(document.querySelector(".toy-track") ?? document.body);
    expect(motion.animate).toHaveBeenCalledTimes(2);

    // SAFETY: the block reads only `matches`.
    window.matchMedia = () => ({ matches: true }) as MediaQueryList;
    fireEvent.click(document.querySelector(".toy-track") ?? document.body);
    expect(motion.animate).toHaveBeenCalledTimes(2);
  } finally {
    // @ts-expect-error jsdom has no matchMedia; the test set one.
    delete window.matchMedia;
    vi.useRealTimers();
  }
});

const BODY = "set save retries: attempts 4, wait 600 ms, backoff double (4 tries · gives up after 4.2 s, then shows one save toast) in “Plan”";

it("ty3_use_these_sends_one_note_with_the_values_and_the_pad_name", async () => {
  const { app } = await mountPad(retry());

  fireEvent.click(use());

  await waitFor(() => expect(sent(app)).toHaveLength(1));
  expect(sent(app)).toEqual([{ to: "docs", kind: "note", body: BODY, replyTo: null }]);
  expect(input()).toBeNull();
});

it("ty3_use_these_sends_the_dragged_values_and_each_press_sends_once", async () => {
  const { app } = await mountPad(retry());

  fireEvent.keyDown(thumb("attempts"), { key: "ArrowRight" });
  fireEvent.keyUp(thumb("attempts"), { key: "ArrowRight" });
  expect(sent(app)).toEqual([]);
  fireEvent.click(use());
  fireEvent.click(use());
  await waitFor(() => expect(sent(app)).toHaveLength(2));
  expect(sent(app)[0]).toMatchObject({ body: expect.stringContaining("attempts 5") });
});

it("ty3_a_block_with_no_agent_line_and_no_home_sends_nothing", async () => {
  const { app } = await mountPad(retry(null));

  fireEvent.click(use());
  await waitFor(() => expect(document.querySelector(".block-delivery")).not.toBeNull());
  expect(sent(app)).toEqual([]);
});

it("ty4_a_changed_block_shows_the_new_values_and_drops_the_drag", async () => {
  const mounted = await mountPad(retry());

  fireEvent.keyDown(thumb("attempts"), { key: "ArrowRight" });
  await waitFor(() => expect(consequence()).toBe(copy.toyRetry(5, "9.0 s", then)));
  mounted.editor.setText(`before\n\n${toy("agent: docs", "model: retry", `title: ${TITLE}`, "attempts: 2 | 1..8", "wait: 100 ms | 50..2000 step 50")}\nafter\n`);
  await waitFor(() => expect(consequence()).toBe(copy.toyRetry(2, "100 ms", null)));
});

it("ty4_a_toy_block_raises_no_toast_alert_or_badge", async () => {
  const { app } = await mountPad(retry());
  fireEvent.click(use());
  await waitFor(() => expect(sent(app)).toHaveLength(1));

  expect(document.querySelector("[role=alert]:not([data-ui-sdk-announcer]), [data-toast], .toast, [data-unseen]")).toBeNull();
});

it("ty4_a_resting_toy_block_starts_no_timer", async () => {
  vi.useFakeTimers();

  try {
    await mountPad(retry());
    const before = vi.getTimerCount();

    vi.advanceTimersByTime(60_000);
    expect(vi.getTimerCount()).toBeLessThanOrEqual(before);
  } finally {
    vi.useRealTimers();
  }
});

const PICK = "`````pick\nagent: docs\n--- One\n````ts\nconst x = 1;\n````\n--- Two\n````ts\nconst y = 2;\n````\n`````\n";

it("ty3_a_click_in_a_toy_and_in_a_pick_reaches_its_handler", async () => {
  const toyed = await mountPad(retry());

  fireEvent.click(use());
  await waitFor(() => expect(sent(toyed.app)).toHaveLength(1));
  cleanup();
  const picked = await mountPad(PICK);
  const options = document.querySelectorAll<HTMLElement>(".pick-option");

  fireEvent.click(options[1] ?? document.body);
  fireEvent.click(options[1] ?? document.body);
  await waitFor(() => expect(sent(picked.app)).toEqual([expect.objectContaining({ to: "docs", body: "picked B “Two” in pick 1 of “Plan”" })]));
});
