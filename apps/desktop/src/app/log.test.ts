import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, it } from "vitest";
import { logFailure } from "./log";

let lines: unknown[] = [];

beforeEach(() => {
  lines = [];
  mockIPC((command, args) => {
    if (command === "plugin:log|log") lines.push(args);
  });
});

afterEach(() => clearMocks());

it("gt32_an_rpc_error_logs_its_code_and_message", async () => {
  logFailure("Terminal gpu_terminal_attach failed.", { code: "terminal_not_found", message: "no native session" });
  logFailure("Terminal gpu_terminal_attach failed.", new Error("boom"));
  logFailure("Terminal gpu_terminal_attach failed.", "plain");
  await expect.poll(() => lines.length).toBe(3);
  expect(lines).toMatchObject([
    { message: "Terminal gpu_terminal_attach failed.: terminal_not_found no native session" },
    { message: "Terminal gpu_terminal_attach failed.: boom" },
    { message: "Terminal gpu_terminal_attach failed.: plain" },
  ]);
});
