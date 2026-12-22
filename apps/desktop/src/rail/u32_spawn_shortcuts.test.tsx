import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, describe, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { agent, workstream } from "../testing/nodes";
import { mountRail, railCallsTo } from "./railFixture";
import { copy } from "./copy";

afterEach(cleanup);

const SPAWNED = agent("fresh", "idle", "starting");

const chord = (key: string, kept: KeyboardEventInit = { metaKey: true }) => fireEvent.keyDown(document, { key, ...kept });

const spawnCalls = (mounted: Awaited<ReturnType<typeof mountRail>>) => railCallsTo(mounted.app, "agent.spawn");

describe("u32 spawn shortcuts and pinned actions", () => {
  it("u32_cmd_n_spawns_an_a_top_level_agent", async () => {
    const mounted = await mountRail([workstream("g")]);
    mounted.app.handlers["agent.spawn"] = () => SPAWNED;
    mounted.rail.select("g");

    chord("n");

    await waitFor(() => expect(railCallsTo(mounted.app, "agent.spawn")).toEqual([{ cwd: "/p", prompt: null, parent: null, model: null, effort: null }]));
  });

  it("u32_a_second_chord_while_a_spawn_is_in_flight_sends_its_own_spawn", async () => {
    const mounted = await mountRail([workstream("g")]);
    mounted.app.handlers["agent.spawn"] = () => new Promise(() => {});

    chord("n");
    chord("n");

    await waitFor(() => expect(railCallsTo(mounted.app, "agent.spawn").length).toBe(2));
  });

  it("u32_the_chords_do_nothing_after_the_daemon_exited", async () => {
    const [exit] = createSignal({ code: 1 });
    const mounted = await mountRail([workstream("g")], [], exit);

    chord("n");
    await Promise.resolve();

    expect(railCallsTo(mounted.app, "agent.spawn")).toEqual([]);
  });

  it("u32_a_failed_chord_spawn_shows_the_error_line", async () => {
    const mounted = await mountRail([workstream("g")]);
    mounted.app.handlers["agent.spawn"] = () => {
      throw new RpcError(-32602, "no workstream");
    };

    chord("n");

    expect((await screen.findByText(/no workstream/)).textContent).toBe("no workstream");
  });

  it.each<[string, KeyboardEventInit]>([
    ["no modifier", {}],
    ["ctrl", { ctrlKey: true }],
    ["alt", { altKey: true }],
    ["cmd and ctrl", { metaKey: true, ctrlKey: true }],
    ["cmd and alt", { metaKey: true, altKey: true }],
  ])("u32_a_plain_n_or_t_spawns_nothing_%s", async (_, kept) => {
    const mounted = await mountRail([workstream("g")]);

    chord("n", kept);
    chord("t", kept);
    await Promise.resolve();

    expect(spawnCalls(mounted)).toEqual([]);
  });

  it("u32_shift_cmd_t_still_spawns_nothing", async () => {
    const mounted = await mountRail([workstream("g")]);

    chord("t", { metaKey: true, shiftKey: true });
    await Promise.resolve();

    expect(spawnCalls(mounted)).toEqual([]);
    expect(screen.queryByLabelText(copy.task)).toBeNull();
  });

  it("u32_with_caps_lock_on_the_chord_still_spawns", async () => {
    const mounted = await mountRail([workstream("g")]);
    mounted.app.handlers["agent.spawn"] = () => SPAWNED;

    chord("N");

    await waitFor(() => expect(railCallsTo(mounted.app, "agent.spawn").length).toBe(1));
  });

  it("u32_the_chords_are_handled_by_the_webview_so_the_browser_never_sees_them", async () => {
    await mountRail([workstream("g")]);

    const handled = [fireEvent.keyDown(document, { key: "n", metaKey: true })];

    const ignored = fireEvent.keyDown(document, { key: "n" });

    expect([handled, ignored]).toEqual([[false], true]);
  });

  it("u32_once_the_rail_is_gone_the_chords_call_nothing", async () => {
    const mounted = await mountRail([workstream("g")]);

    cleanup();
    chord("n");
    chord("t");
    await Promise.resolve();

    expect(spawnCalls(mounted)).toEqual([]);
  });

});
