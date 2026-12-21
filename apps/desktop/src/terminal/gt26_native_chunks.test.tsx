import { expect, it, vi } from "vitest";
import { createRoot } from "solid-js";
import { node, info } from "../testing/nodes";
import { connectFakeProject, fakeEmulators, subscribed } from "./paneHarness";
import { createScreens } from "./screens";

it("gt26_a_redraw_after_idle_output_reaches_the_native_surface_without_a_frame_wait", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance", "requestAnimationFrame", "cancelAnimationFrame"] });

  const { app, connected } = await connectFakeProject([node("cc")], [info("t-cc")]);
  const { factory, made } = fakeEmulators();

  const screens = createRoot(() => createScreens(connected, (id) => {
    const emulator = factory(id);
    const write = emulator.write;

    return { ...emulator, parsesOffThread: true, write: (bytes, done) => {
      write(bytes);

      if (!bytes.length) return done?.();
      // Every write costs one 5 ms IPC round trip, whatever its size: the Tauri latency report's p95 is 3 ms on an idle Mac.
      setTimeout(() => done?.(), 5);
    } };
  }));

  try {
    screens.show("t-cc", document.body.appendChild(document.createElement("div")));
    await subscribed(app, "t-cc");
    await vi.waitFor(() => expect(app.calls.filter(call => call.method === "terminal.snapshot")).toHaveLength(1));

    // Claude Code's spinner between toggles: small synchronized updates.
    for (let tick = 0; tick < 5; tick++) {
      app.emitOutput("t-cc", "\x1b[?2026h\x1b[53;3H* Baked\x1b[?2026l");
      await vi.advanceTimersByTimeAsync(100);
    }

    const written = () => made.get("t-cc")?.written ?? [];
    const before = written().length;
    // A recorded ctrl+o toggle redraws a 180x55 screen in about 5 KB.
    const redraw = `\x1b[?2026h${"\x1b[38;2;168;168;168m  Read 490 lines\r\n".repeat(140)}\x1b[?2026l`;

    // Start just after a display frame, so the next one is 16 ms away.
    await vi.advanceTimersToNextFrame();
    // The PTY hands it over in 1 KB reads; the first starts a write before the rest arrive.
    app.emitOutput("t-cc", redraw.slice(0, 1024));
    app.emitOutput("t-cc", redraw.slice(1024));
    // Two round trips, with no wait for a display frame between them.
    await vi.advanceTimersByTimeAsync(10);

    const sizes = written().slice(before).map(bytes => bytes.length);

    expect(redraw.length).toBeGreaterThan(4900);
    expect(sizes).toEqual([1024, redraw.length - 1024]);
  } finally {
    screens.dispose();
    document.body.replaceChildren();
    vi.useRealTimers();
  }
});
