import { afterEach, expect, it, vi } from "vitest";
import { callNativeNow } from "./nativeProtocol";
import { subscribeNativeSurfaceEvents, type NativeSurfaceEventHandlers } from "./nativeSurfaceEvents";

const surface = (id: string) => ({
  id: () => id,
  isDisposed: () => false,
  sentinel: document.createElement("div"),
  unlisteners: [],
  onInput: vi.fn(),
  onLink: vi.fn(),
  onHover: vi.fn(),
  onFrame: vi.fn(),
  onRows: vi.fn(),
  onScroll: vi.fn(),
  onFocus: vi.fn(),
  onLost: vi.fn(),
}) satisfies NativeSurfaceEventHandlers;

const release = (handlers: NativeSurfaceEventHandlers) => {
  for (const unlisten of handlers.unlisteners.splice(0)) unlisten();
};

type Listen = { event: string; handler: (event: { payload: { terminalId: string } }) => void };

afterEach(() => vi.unstubAllGlobals());

it("gt11_surfaces_share_one_listener_per_event_until_the_last_leaves", async () => {
  const listens: Listen[] = [];
  let unlistens = 0;

  vi.stubGlobal("__TAURI_INTERNALS__", {
    transformCallback: (handler: Listen["handler"]) => handler,
    invoke: async (command: string, args: Listen) => {
      if (command === "plugin:event|listen") listens.push(args);

      if (command === "plugin:event|unlisten") unlistens += 1;

      return listens.length;
    },
  });
  vi.stubGlobal("__TAURI_EVENT_PLUGIN_INTERNALS__", { unregisterListener: () => {} });

  const first = surface("a");
  const second = surface("b");

  await Promise.all([subscribeNativeSurfaceEvents(first), subscribeNativeSurfaceEvents(second)]);

  const events = first.unlisteners.length;

  expect(listens).toHaveLength(events);

  listens.find(({ event }) => event === "gpu-terminal:frame")?.handler({ payload: { terminalId: "b" } });

  expect(first.onFrame).not.toHaveBeenCalled();
  expect(second.onFrame).toHaveBeenCalledExactlyOnceWith("", undefined, false);

  release(first);
  expect(unlistens).toBe(0);

  release(second);
  await vi.waitFor(() => expect(unlistens).toBe(events));
});

it("gt11_a_write_sends_its_bytes_raw_and_names_the_terminal_in_a_header", async () => {
  const invoke = vi.fn(async () => null);

  vi.stubGlobal("__TAURI_INTERNALS__", { invoke });

  const bytes = Uint8Array.of(27, 91, 109);

  await callNativeNow("gpu_terminal_write", { terminalId: "/a b/é::t#1", bytes });

  expect(invoke).toHaveBeenCalledExactlyOnceWith(
    "plugin:gpu-terminal|gpu_terminal_write",
    bytes,
    { headers: { "terminal-id": "%2Fa%20b%2F%C3%A9%3A%3At%231" } },
  );
});
