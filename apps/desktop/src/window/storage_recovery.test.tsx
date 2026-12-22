import { cleanup, render, screen } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { storageIdle, useBrowserStorage } from "../state/storage";
import { StorageRecovery } from "./StorageRecovery";

const disk = new Map<string, unknown>();

afterEach(() => {
  cleanup();
  disk.clear();
  vi.unstubAllGlobals();
  useBrowserStorage(window.localStorage);
});

it("fp11555c_startup_removes_every_leftover_scrollback_entry", async () => {
  for (let index = 0; index < 185; index++) disk.set(`roundup:terminal-scrollback:/p:inc-${index}`, { version: 1, value: "x".repeat(11_000) });

  disk.set("roundup:other", { version: 1, value: 1 });

  vi.stubGlobal("__TAURI_INTERNALS__", { invoke: async (command: string, args: { key: string }) => {
    if (command === "plugin:store|load") return 1;

    if (command === "plugin:store|entries") return [...disk];

    if (command === "plugin:store|delete") return disk.delete(args.key);

    if (command === "plugin:resources|close" || command === "plugin:store|save" || command === "plugin:log|log") return;

    throw new Error(`Unexpected native command: ${command}`);
  } });

  render(() => <StorageRecovery><p>ready</p></StorageRecovery>);
  await screen.findByText("ready");
  await storageIdle();

  expect([...disk.keys()]).toEqual(["roundup:other"]);
  expect(JSON.stringify([...disk]).length).toBeLessThan(100_000);
});
