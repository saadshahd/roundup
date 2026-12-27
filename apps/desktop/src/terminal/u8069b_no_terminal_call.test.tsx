import { cleanup, screen } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import * as tauri from "../app/tauri";
import { info } from "../testing/nodes";
import { mountCentre } from "../testing/centreFixture";
import { connectFakeProject, mountPane } from "./paneHarness";
import { restoreScrollback } from "./scrollback";
import { subscribeOutput } from "./stream";
import type { Emulator } from "./emulator";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const mode: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

describe("U8069b", () => {
  it("u8069b_selecting_an_extension_node_sends_no_terminal_call_and_shows_no_failure", async () => {
    const { app } = await mountCentre([mode], { select: mode.id, prepare: (fake) => { fake.handlers["panel.read"] = () => ({ dir: "/hum", render: "r", panel: { root: "r", elements: { r: { kind: "stack", children: [] } } } }); } });

    await new Promise((resolve) => setTimeout(resolve, 50));

    expect(app.calls.filter((call) => call.method.startsWith("terminal.") && !["terminal.list", "terminal.scheme"].includes(call.method))).toEqual([]);
    expect(app.outputSubscriptions).toEqual([]);
    expect(screen.queryByText(/Terminal output stopped/)).toBeNull();
  });

  it("u8069b_a_terminal_call_without_an_id_is_refused_and_logs_the_missing_id", async () => {
    const logged = vi.spyOn(tauri, "writeAppLog").mockResolvedValue(undefined);
    const { app, screens } = await mountPane([]);

    screens().resize("", { cols: 80, rows: 24 });

    expect(app.calls.filter((call) => call.method === "terminal.resize")).toEqual([]);
    expect(logged.mock.calls.map(([, line]) => line)).toEqual(["terminal.resize: missing terminal id"]);
  });

  it("u8069b_catch_up_and_output_calls_without_an_id_are_refused_and_log_the_missing_id", async () => {
    const logged = vi.spyOn(tauri, "writeAppLog").mockResolvedValue(undefined);
    const { app, connected } = await connectFakeProject([]);

    // SAFETY: the guard returns before the emulator is touched, so no Emulator member is read.
    const restored = await restoreScrollback(connected, "", "inc", {} as Emulator, true, 0, () => true);
    const watched = await subscribeOutput(connected.app, "", () => {}, () => true);

    expect([restored, watched]).toEqual([null, null]);
    expect(app.calls.filter((call) => call.method === "terminal.catchUp")).toEqual([]);
    expect(app.outputSubscriptions).toEqual([]);
    expect(logged.mock.calls.map(([, line]) => line)).toEqual(["terminal.catchUp: missing terminal id", "terminal.output: missing terminal id"]);
  });

  it("u8069c_typing_into_a_terminal_without_an_id_sends_no_write_and_logs_the_missing_id", async () => {
    const logged = vi.spyOn(tauri, "writeAppLog").mockResolvedValue(undefined);
    const { app, emulators, screens } = await mountPane([]);
    const host = document.body.appendChild(document.createElement("div"));
    const field = host.appendChild(document.createElement("textarea"));

    field.dataset.terminal = "";
    screens().show("", host);
    field.focus();
    emulators.get("")?.type(new Uint8Array([65]));
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(app.calls.filter((call) => call.method === "terminal.write")).toEqual([]);
    expect(logged.mock.calls.map(([, line]) => line)).toContain("terminal.write: missing terminal id");
  });

  it("u8069c_loading_a_snapshot_without_an_id_sends_no_snapshot_and_logs_the_missing_id", async () => {
    const logged = vi.spyOn(tauri, "writeAppLog").mockResolvedValue(undefined);
    const { app, screens } = await mountPane([], [info("", { running: false, exit_code: 0 })]);

    screens().show("", document.body.appendChild(document.createElement("div")));
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(app.calls.filter((call) => call.method === "terminal.snapshot")).toEqual([]);
    expect(logged.mock.calls.map(([, line]) => line)).toContain("terminal.snapshot: missing terminal id");
  });
});
