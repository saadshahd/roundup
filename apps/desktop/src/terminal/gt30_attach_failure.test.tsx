import { emit } from "@tauri-apps/api/event";
import { clearMocks } from "@tauri-apps/api/mocks";
import { fireEvent, screen, within } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { registerKeys } from "../keys/registry";
import { setupMockIpc } from "../testing/nativeEmulatorHarness";
import { createNativeGpuEmulators } from "./nativeEmulator";
import { createNativeCaller } from "./nativeProtocol";

afterEach(() => { clearMocks(); document.body.replaceChildren(); });

const attachRefusal = "plugin:gpu-terminal|gpu_terminal_attach";

const mountHost = () => {
  const host = document.createElement("div");

  document.body.append(host);
  host.getBoundingClientRect = () => ({ x: 0, y: 0, width: 800, height: 400, top: 0, left: 0, right: 800, bottom: 400, toJSON: () => ({}) });

  return host;
};

const refuse = (cmd: string): never => { throw { code: "terminal_not_found", message: `no native session for ${cmd}` }; };

it("gt30_a_failed_attach_shows_an_error_state", async () => {
  const { forCmd } = setupMockIpc(cmd => (cmd === attachRefusal ? refuse(cmd) : undefined));
  const host = mountHost();

  await createRoot(async dispose => {
    const emulator = createNativeGpuEmulators()("t-30");

    await emulator.ready;
    emulator.show(host, true);

    const alert = await screen.findByRole("alert");

    expect(within(alert).getAllByRole("button")).toHaveLength(2);
    expect(forCmd("gpu_terminal_attach")).toHaveLength(1);
    emulator.dispose();
    dispose();
  });
});

it("gt30_retry_attaches_again", async () => {
  let refusing = true;
  const { forCmd } = setupMockIpc(cmd => (cmd === attachRefusal && refusing ? refuse(cmd) : undefined));
  const host = mountHost();

  await createRoot(async dispose => {
    const emulator = createNativeGpuEmulators()("t-30r");

    await emulator.ready;
    emulator.show(host, true);
    await screen.findByRole("alert");
    refusing = false;

    const [retry] = within(screen.getByRole("alert")).getAllByRole("button");

    if (!retry) throw new Error("expected the Retry button");

    fireEvent.click(retry);
    await expect.poll(() => forCmd("gpu_terminal_attach")).toHaveLength(2);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(host.querySelector(".gpu-terminal-host")).not.toBeNull();
    emulator.dispose();
    dispose();
  });
});

it("gt31_commands_wait_for_the_attach", async () => {
  const order: string[] = [];

  const { forCmd } = setupMockIpc(cmd => {
    order.push(cmd.split("|")[1] ?? cmd);

    return cmd === attachRefusal ? new Promise<void>(resolve => { setTimeout(resolve, 30); }) : undefined;
  });

  const host = mountHost();

  await createRoot(async dispose => {
    registerKeys({ kind: "app" }, [{ chords: ["alt+Digit1"], run: () => {} }]);

    const emulator = createNativeGpuEmulators()("t-31");

    await emulator.ready;
    emulator.show(host, true);
    await expect.poll(() => forCmd("gpu_terminal_set_reserved_keys")).toHaveLength(1);

    expect(order[0]).toBe("gpu_terminal_attach");
    emulator.dispose();
    dispose();
  });
});

it("gt31_a_failed_attach_drops_the_queued_commands", async () => {
  const { forCmd } = setupMockIpc(cmd => (cmd === attachRefusal ? refuse(cmd) : undefined));
  const host = mountHost();

  await createRoot(async dispose => {
    registerKeys({ kind: "app" }, [{ chords: ["alt+Digit1"], run: () => {} }]);

    const emulator = createNativeGpuEmulators()("t-31f");

    await emulator.ready;
    emulator.show(host, true);
    await screen.findByRole("alert");
    await new Promise(resolve => { setTimeout(resolve, 50); });
    expect(forCmd("gpu_terminal_set_reserved_keys")).toHaveLength(0);
    expect(forCmd("gpu_terminal_set_theme")).toHaveLength(0);
    expect(forCmd("gpu_terminal_set_font")).toHaveLength(0);
    expect(forCmd("gpu_terminal_focus")).toHaveLength(0);
    emulator.dispose();
    dispose();
  });
});

it("gt31_commands_issued_before_the_attach_are_dropped_when_it_fails", async () => {
  const { forCmd } = setupMockIpc(cmd => (cmd === attachRefusal ? refuse(cmd) : undefined));
  const caller = createNativeCaller();
  const rect = { x: 0, y: 0, width: 800, height: 400 };

  const busy = caller.call("gpu_terminal_detach", { terminalId: "t-31b" });
  const write = caller.call("gpu_terminal_write", { terminalId: "t-31b", bytes: new Uint8Array([97]) });
  const chords = caller.call("gpu_terminal_set_reserved_keys", { terminalId: "t-31b", keys: { nextKey: false, chords: [] } });

  await expect(caller.call("gpu_terminal_attach", { terminalId: "t-31b", rect, dpr: 1 })).rejects.toBeDefined();
  await busy;
  await write;
  await chords;
  expect(forCmd("gpu_terminal_write")).toHaveLength(0);
  expect(forCmd("gpu_terminal_set_reserved_keys")).toHaveLength(0);
});

it("gt51_a_lost_terminal_shows_the_error_state_and_retry_attaches_the_same_one", async () => {
  const { forCmd } = setupMockIpc();
  const host = mountHost();

  await createRoot(async dispose => {
    const emulator = createNativeGpuEmulators()("t-51");

    await emulator.ready;
    emulator.show(host, true);
    await vi.waitFor(() => expect(forCmd("gpu_terminal_set_rect").length).toBeGreaterThan(0));
    expect(screen.queryByRole("alert")).toBeNull();
    const attachedIds = () => forCmd("gpu_terminal_attach").map(call => JSON.stringify(call.args));
    const terminalId: unknown = JSON.parse(attachedIds()[0] ?? "{}").terminalId;

    await emit("gpu-terminal:lost", { terminalId });

    const [retry] = within(await screen.findByRole("alert")).getAllByRole("button");

    if (!retry) throw new Error("expected the Retry button");

    fireEvent.click(retry);
    await vi.waitFor(() => expect(forCmd("gpu_terminal_attach")).toHaveLength(2));

    expect(JSON.parse(attachedIds()[1] ?? "{}").terminalId).toBe(terminalId);
    expect(forCmd("gpu_terminal_detach")).toHaveLength(0);
    emulator.dispose();
    dispose();
  });
});
