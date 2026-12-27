import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";
import { heldReads } from "../testing/pageStreams";
import type { OutputMessage } from "./seam";
import { createTauriApp } from "./tauri";

afterEach(clearMocks);

const host = (offset = 7) => {
  const streams = new Map<unknown, ReturnType<typeof heldReads>>();
  const started: unknown[] = [];
  const stopped: unknown[] = [];

  mockIPC((command, args) => {
    if (command === "terminal_output" && args && "stream" in args) {
      const { stream, ...asked } = args;

      streams.set(stream, heldReads());
      started.push(asked);

      return offset;
    }

    if (command === "stream_read" && args && "stream" in args) return streams.get(args.stream)?.read();

    if (command === "terminal_output_stop") stopped.push(args);

    return null;
  });

  return { started, stopped, send: async (index: number, ...messages: OutputMessage[]) => [...streams.values()][index]?.send(...messages) };
};

describe("x14 the Tauri output stream", () => {
  it("x14_app_adapter_passes_raw_buffers_unchanged_and_a_released_subscription_hears_nothing", async () => {
    const { send, stopped } = host();
    const heard: OutputMessage[] = [];

    const subscription = await createTauriApp().forProject("/p").selectOutput("t1", (message) => heard.push(message));
    const raw = Uint8Array.of(0, 27, 255, 0xe2, 0x82);

    await send(0, raw, { gap: { from: 5, to: 9 } });
    await subscription.release();
    await send(0, Uint8Array.of(1));

    expect([subscription.offset, heard, stopped]).toEqual([7, [raw, { gap: { from: 5, to: 9 } }], [{ path: "/p", id: "t1" }]]);
    expect(heard[0]).toBeInstanceOf(Uint8Array);
  });

  it("oe4_app_adapter_asks_for_a_view_and_the_line_it_starts_at", async () => {
    const { started } = host();
    const app = createTauriApp().forProject("/p");

    await app.selectOutput("t1", () => {}, { line: 42 });
    await app.selectOutput("t1", () => {}, {});
    await app.selectOutput("t1", () => {});

    expect(started).toEqual([{ path: "/p", id: "t1", view: true, line: 42 }, { path: "/p", id: "t1", view: true }, { path: "/p", id: "t1" }]);
  });

  it("x14_app_adapter_replacement_silences_the_old_subscription_and_its_release_stops_nothing", async () => {
    const { send, stopped } = host();
    const app = createTauriApp().forProject("/p");
    const old: OutputMessage[] = [];
    const current: OutputMessage[] = [];

    const first = await app.selectOutput("t1", (message) => old.push(message));

    await app.selectOutput("t1", (message) => current.push(message));
    await send(0, Uint8Array.of(1));
    await send(1, Uint8Array.of(2));
    await first.release();

    expect([old, current, stopped]).toEqual([[], [Uint8Array.of(2)], []]);
  });
});
