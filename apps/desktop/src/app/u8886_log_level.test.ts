import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { logBug, logFailure, logFailureAs } from "./log";

let lines: unknown[] = [];

beforeEach(() => {
  lines = [];
  mockIPC((command, args) => {
    if (command === "plugin:log|log") lines.push(args);
  });
});

afterEach(() => { clearMocks(); vi.restoreAllMocks(); });

const flush = () => new Promise<void>(resolve => { setTimeout(resolve, 0); });

it("u8886a_a_handled_failure_logs_at_warn", async () => {
  logFailure("Terminal live failed without a user start", new Error("gone"));
  expect(logFailureAs("Terminal clipboard write failed", "fallback")("denied")).toBe("fallback");
  await flush();
  expect(lines).toMatchObject([
    { level: 4, message: "Terminal live failed without a user start: gone" },
    { level: 4, message: "Terminal clipboard write failed: denied" },
  ]);
});

it("u8886b_a_bug_logs_at_error_through_its_own_function", async () => {
  logBug("terminal.open: missing terminal id");
  await flush();
  expect(lines).toMatchObject([{ level: 5, message: "terminal.open: missing terminal id" }]);
});

it("u8886c_a_handled_rejection_writes_one_warn_line", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
  await Promise.reject(new Error("no reply within 30s")).catch(logFailureAs("agent.servers failed", undefined));
  await flush();
  expect(lines).toMatchObject([{ level: 4, message: "agent.servers failed: no reply within 30s" }]);
  expect(error).not.toHaveBeenCalled();
});

it("u8886d_a_run_of_identical_failures_writes_one_line", async () => {
  for (let i = 0; i < 10; i++) logFailure("extension.settings", "no reply within 30s");
  logFailure("extension.capabilities", "no reply within 30s");
  logFailure("extension.settings", "no reply within 30s");
  await flush();
  expect(lines).toMatchObject([
    { message: "extension.settings: no reply within 30s" },
    { message: "extension.capabilities: no reply within 30s" },
    { message: "extension.settings: no reply within 30s" },
  ]);
});
