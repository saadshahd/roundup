import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { webChime } from "./chime";

class FakeNode {
  onended: (() => void) | undefined;
  disconnect = vi.fn();
  connect = vi.fn();
  start = vi.fn();
  stop = vi.fn();
  frequency = { value: 0 };
  gain = { setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() };
}

class FakeContext {
  currentTime = 0;
  destination = {};
  suspend = vi.fn(() => Promise.resolve());
  resume = vi.fn(() => Promise.resolve());
  gains: FakeNode[] = [];
  tones: FakeNode[] = [];

  createGain() {
    const node = new FakeNode();
    this.gains.push(node);

    return node;
  }

  createOscillator() {
    const node = new FakeNode();
    this.tones.push(node);

    return node;
  }
}

let contexts: FakeContext[] = [];

const only = () => {
  const [context] = contexts;

  if (!context) throw new Error("no AudioContext was made");

  return context;
};

const end = (context: FakeContext, chime: number) => context.tones[chime * 2 + 1]?.onended?.();

beforeEach(() => {
  contexts = [];
  vi.stubGlobal(
    "AudioContext",
    class extends FakeContext {
      constructor() {
        super();
        contexts.push(this);
      }
    },
  );
});

afterEach(() => vi.unstubAllGlobals());

test("u11266a_a_finished_chime_disconnects_and_suspends", () => {
  webChime()();
  const context = only();
  expect(context.suspend).not.toHaveBeenCalled();

  end(context, 0);

  expect(context.gains[0]?.disconnect).toHaveBeenCalledTimes(1);
  expect(context.suspend).toHaveBeenCalledTimes(1);
});

test("u11266a_a_later_chime_resumes_and_overlapping_chimes_suspend_after_the_last", () => {
  const chime = webChime();
  chime();
  chime();
  const context = only();

  end(context, 0);
  expect(context.gains[0]?.disconnect).toHaveBeenCalledTimes(1);
  expect(context.gains[1]?.disconnect).not.toHaveBeenCalled();
  expect(context.suspend).not.toHaveBeenCalled();

  end(context, 1);
  expect(context.gains[1]?.disconnect).toHaveBeenCalledTimes(1);
  expect(context.suspend).toHaveBeenCalledTimes(1);

  chime();
  expect(contexts).toHaveLength(1);
  expect(context.resume).toHaveBeenCalledTimes(3);
});
