import { afterEach, expect, it, vi } from "vitest";
import { createXtermEmulators } from "./emulator";

afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

const emulator = () => {
  vi.useFakeTimers();
  vi.stubGlobal("matchMedia", () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }));
  vi.stubGlobal("requestAnimationFrame", () => 1);
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  const made = createXtermEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }))("t-a");
  const host = document.createElement("div");
  document.body.append(host);

  return { made, host };
};

const prepare = (made: ReturnType<typeof emulator>["made"], ...args: Parameters<NonNullable<ReturnType<typeof emulator>["made"]["prepare"]>>) => {
  if (!made.prepare) throw new Error("no prepare");

  return made.prepare(...args);
};

const show = (host: HTMLElement, visible: boolean) => {
  Object.defineProperty(host, "checkVisibility", { value: () => visible });
  Object.defineProperty(host, "clientWidth", { value: 800 });
  Object.defineProperty(host, "clientHeight", { value: 480 });
};

it("sp10_prepare_fits_without_animation_frames", async () => {
  const { made, host } = emulator();
  show(host, true);
  const size = prepare(made, host, () => true, AbortSignal.timeout(5_000));
  await vi.advanceTimersByTimeAsync(1_000);
  const fitted = await size;
  expect(fitted.cols).toBeGreaterThan(0);
  expect(fitted.rows).toBeGreaterThan(0);
});

it("sp10_prepare_hidden_host_rejects_at_the_bound", async () => {
  const { made, host } = emulator();
  show(host, false);
  const controller = new AbortController();
  const size = prepare(made, host, () => true, controller.signal);
  const outcome = size.then(() => "fitted", () => "rejected");
  await vi.advanceTimersByTimeAsync(4_900);
  controller.abort(new Error("bound"));
  expect(await outcome).toBe("rejected");
});
