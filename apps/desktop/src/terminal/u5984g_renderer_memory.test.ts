import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";
import { afterEach, expect, it, vi } from "vitest";
import { atlasTrimmer, releaseWebgl, type Renderer, type RendererAddon } from "./renderer";

afterEach(() => vi.useRealTimers());

const addon = () => {
  let grew: (page: HTMLCanvasElement) => void = () => {};

  const subscribe = (listener: (page: HTMLCanvasElement) => void) => {
    grew = listener;

    return { dispose() {} };
  };

  const clearTextureAtlas = vi.fn();

  const fake: RendererAddon = { activate() {}, dispose: vi.fn(), onContextLoss: () => ({ dispose() {} }), onAddTextureAtlasCanvas: subscribe, clearTextureAtlas };

  return { fake, clearTextureAtlas, grow: () => grew(document.createElement("canvas")) };
};

it("u5984g_a_released_renderer_zeroes_its_own_canvases_and_leaves_the_shared_atlas_page", () => {
  const element = document.createElement("div");
  const screen = element.appendChild(document.createElement("canvas"));
  const page = document.createElement("canvas");
  screen.width = 800; screen.height = 600; page.width = 2048; page.height = 2048;
  const { fake } = addon();
  const sizeAtDispose = vi.mocked(fake.dispose).mockImplementation(() => [screen.width, screen.height]);

  releaseWebgl({ element }, fake);

  expect(sizeAtDispose).toHaveReturnedWith([0, 0]);
  expect([screen.width, screen.height]).toEqual([0, 0]);
  expect([page.width, page.height]).toEqual([2048, 2048]);
});

it("u5984g_a_replay_that_grew_the_atlas_clears_it_once_writes_stop", () => {
  vi.useFakeTimers();
  const { fake, clearTextureAtlas, grow } = addon();
  const renderer: Renderer = { kind: "webgl", addon: fake };
  const trim = atlasTrimmer({ element: undefined }, () => renderer, 1000);

  trim.wrote();
  grow();
  vi.advanceTimersByTime(900);
  trim.wrote();
  vi.advanceTimersByTime(900);
  expect(clearTextureAtlas).not.toHaveBeenCalled();

  vi.advanceTimersByTime(200);
  expect(clearTextureAtlas).toHaveBeenCalledOnce();

  trim.wrote();
  vi.advanceTimersByTime(2000);
  expect(clearTextureAtlas).toHaveBeenCalledOnce();
});

it("u5984g_a_trimmer_lets_a_released_renderer_be_collected", async () => {
  setFlagsFromString("--expose-gc");
  const gc: () => void = runInNewContext("gc");
  let renderer: Renderer = { kind: "webgl", addon: addon().fake };
  const released = new WeakRef(renderer.addon);
  const trim = atlasTrimmer({ element: undefined }, () => renderer, 1000);

  trim.wrote();
  renderer = { kind: "parked" };
  await new Promise(resolve => setTimeout(resolve));
  gc();

  expect(released.deref()).toBeUndefined();
});
