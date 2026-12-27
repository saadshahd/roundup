import { cleanup } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { createScreens } from "./screens";
import type { Emulator } from "./emulator";
import { connectFakeProject, fakeEmulators, subscribed } from "./paneHarness";
import { info } from "../testing/nodes";

afterEach(() => { cleanup(); localStorage.clear(); });

const text = (chunks: Uint8Array[] | undefined): string => (chunks ?? []).map(chunk => new TextDecoder().decode(chunk)).join("");

const mount = async (alter: (emulator: Emulator) => void) => {
  const { app, connected } = await connectFakeProject([], [info("t1")]);

  await connected.rail.refresh({ terminals: true });
  app.handlers["terminal.snapshot"] = () => ({ cols: 100, rows: 30, after: 0, data: btoa("first") });

  const { factory, made } = fakeEmulators();

  const screens = createRoot(() => createScreens(connected, (id, copy) => {
    const emulator = factory(id, copy);

    alter(emulator);

    return emulator;
  }));

  return { app, screens, made, host: () => document.createElement("div") };
};

const shownTwice = async (kept: boolean) => {
  const covered: boolean[] = [];

  const { app, screens, host } = await mount((emulator) => {
    emulator.setRestoring = (on) => { covered.push(on); };

    if (kept) Object.assign(emulator, { compact: () => Promise.resolve(0) });
  });

  screens.show("t1", host());
  await subscribed(app, "t1");
  await vi.waitFor(() => expect(covered.at(-1)).toBe(false));
  screens.hide("t1");

  const before = covered.length;

  screens.show("t1", host());

  return covered.slice(before);
};

it("gt59_a_kept_gpu_terminal_is_not_covered_while_it_catches_up", async () => {
  expect(await shownTwice(true)).toEqual([]);
  expect(await shownTwice(false)).toEqual([true]);
});

it("gt59_a_terminal_hidden_while_its_snapshot_is_drawn_shows_that_output_once", async () => {
  const parsed: (() => void)[] = [];

  const { app, screens, made, host } = await mount((emulator) => {
    const write = emulator.write;

    emulator.write = (bytes, done) => { write(bytes);

 if (done) parsed.push(done); };
  });

  screens.show("t1", host());
  await vi.waitFor(() => expect(parsed).toHaveLength(1));
  screens.hide("t1");
  parsed.shift()?.();

  screens.show("t1", host());
  await subscribed(app, "t1");
  await vi.waitFor(() => expect(app.calls.filter(call => call.method === "terminal.catchUp" || call.method === "terminal.snapshot")).toHaveLength(2));
  await new Promise(resolve => setTimeout(resolve));

  expect(text(made.get("t1")?.written)).toBe("first");
});
