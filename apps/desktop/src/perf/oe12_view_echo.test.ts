import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { frameOf } from "../testing/viewFrames";
import { createKeystrokeProbe, typeKeys } from "./keystrokes";
import { sleep } from "./run";

const encode = (text: string) => new TextEncoder().encode(text);

const typedOn = (cols: number, start: number) => {
  let at = 0;
  const probe = createKeystrokeProbe(() => at, "a", () => "shell", "run", true);

  const paint = (length: number) => {
    const cursor = Math.min(length % cols === 0 && length > 0 ? length - 1 : length, 2 * cols - 1);
    const text = "a".repeat(length);
    const frame = encode(frameOf({ cols, rows: [{ text: text.slice(0, cols), wraps: length > cols }, { text: text.slice(cols), wraps: false }], first: 0, top: 0, end: 2, cursor: { row: Math.floor(cursor / cols), col: cursor % cols } }));

    at += 1;
    probe.arrived(frame, "shell");
    probe.written(frame, "shell");
    at += 1;
    probe.rendered("shell");
  };

  paint(start);

  return { probe, paint, press: () => { at += 1; void probe.keydown(); at += 1; probe.input("shell"); } };
};

it("oe12_a_frame_without_the_echo_does_not_end_the_sample", () => {
  const { probe, paint, press } = typedOn(8, 2);

  press();
  paint(2);
  expect(probe.summary(0)).toMatchObject({ n: 0 });
  paint(3);
  expect(probe.summary(0)).toMatchObject({ n: 1, dropped: 0, p95: 5 });
});

it("oe12_an_echo_on_the_last_cell_of_a_row_ends_its_sample", () => {
  const { probe, paint, press } = typedOn(8, 7);

  press();
  paint(8);
  expect(probe.summary(0)).toMatchObject({ n: 1, dropped: 0, p95: 3 });
});

beforeEach(() => void vi.useFakeTimers({ toFake: ["setTimeout", "performance"] }));

afterEach(() => void vi.useRealTimers());

const typedOver = async (count: number, delay: (key: number) => number | null, { cols = 8, selected = true } = {}) => {
  let target = selected ? "shell" : null;
  let length = 5;
  let sent = 0;
  const probe = createKeystrokeProbe(() => performance.now(), "a", () => target, "run", true);

  const paint = () => {
    const col = length % cols;
    const shown = Math.max(0, Math.floor((length - 1) / cols));
    const waits = length > 0 && col === 0;
    const text = "a".repeat(waits ? cols : col);

    const frame = encode(frameOf({ cols, rows: [{ text, wraps: false }], first: 0, top: shown, end: shown + 1, cursor: { row: 0, col: waits ? cols - 1 : col } }));

    probe.arrived(frame, "shell");
    probe.written(frame, "shell");
    probe.rendered("shell");
  };

  paint();
  target = "shell";

  const typing = typeKeys(probe, {
    press: () => {
      const wait = delay(sent);

      sent += 1;

      if (wait !== null) setTimeout(() => { length += 1; paint(); }, wait);
    },
    sleep,
    random: () => 0.5,
    expired: () => false,
    input: () => ({ connected: true, focused: false }),
  }, count);

  await vi.runAllTimersAsync();
  await typing;

  return probe;
};

it.each([0, 2, 3, 7])("oe12_an_echo_that_never_comes_costs_one_key: key %i", async (lost) => {
  const probe = await typedOver(40, (key) => (key === lost ? null : 9));

  expect(probe.summary(0)).toMatchObject({ n: 39, dropped: 1, p50: 9, max: 9 });
  expect(probe.firstDrop()).toEqual({
    key: lost, first: 5 + lost, cols: 8, cursor: lost === 3 ? 7 : 5 + lost, input: { connected: true, focused: false }, reached_ms: { keydown: 0 },
  });
});

it("oe12_echoes_that_all_come_late_are_never_counted_as_fast", async () => {
  const probe = await typedOver(20, () => 700);

  expect(probe.summary(0)).toMatchObject({ n: 0, dropped: 20 });
  expect(probe.firstDrop()).toMatchObject({ key: 0, reached_ms: { parsed: 700 } });
});

it("oe12_an_echo_later_than_the_wait_withdraws_the_key_it_was_credited_to", async () => {
  const probe = await typedOver(20, (key) => (key === 4 ? 2535 : 9));

  expect(probe.summary(0)).toMatchObject({ n: 18, dropped: 2, p50: 9, max: 9 });
});

it("oe12_a_frame_painted_before_the_terminal_is_chosen_still_places_the_first_key", async () => {
  const probe = await typedOver(40, () => 9, { selected: false });

  expect(probe.summary(0)).toMatchObject({ n: 40, dropped: 0 });
});
