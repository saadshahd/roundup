import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, it } from "vitest";
import { batchOf } from "../testing/pageStreams";
import type { StreamMessage } from "../testing/pageStreams";
import { readStream } from "./pageStream";
import { createTauriApp } from "./tauri";

afterEach(clearMocks);

const readAll = async (batches: readonly Promise<ArrayBuffer>[], onMessage: (message: StreamMessage) => void) => {
  const asked: number[] = [];
  const failures: unknown[] = [];

  await readStream(batch => {
    asked.push(batch);

    return batches[batch] ?? Promise.reject(new Error("the read failed"));
  }, onMessage, cause => failures.push(cause));

  return { asked, failures };
};

it("oe14_the_page_hears_every_message_once_in_order_until_the_stream_ends", async () => {
  const heard: unknown[] = [];
  const raw = Uint8Array.of(0, 27, 255);
  const read = await readAll([batchOf(raw, { gap: { from: 3, to: 9 } }, new Uint8Array()), batchOf("é"), batchOf()], message => heard.push(message));

  expect(heard).toEqual([raw, { gap: { from: 3, to: 9 } }, new Uint8Array(), "é"]);
  expect(read).toEqual({ asked: [0, 1, 2], failures: [] });
});

it("oe14_a_listener_that_throws_is_reported_and_loses_no_later_message", async () => {
  const heard: unknown[] = [];
  const broken = new Error("the listener broke");

  const read = await readAll([batchOf(1, 2), batchOf(3), batchOf()], message => {
    if (message === 1) throw broken;

    heard.push(message);
  });

  expect([heard, read.failures]).toEqual([[2, 3], [broken]]);
});

it("oe14_a_failed_read_is_written_to_the_app_log_and_not_tried_again", async () => {
  const called: unknown[] = [];

  mockIPC((command, args) => {
    called.push(command === "plugin:log|log" ? args : command);

    if (command === "stream_read") throw new Error("the read failed");

    return 0;
  });
  await createTauriApp().forProject("/p").subscribe(() => {});
  await new Promise(resolve => setTimeout(resolve, 0));

  expect(called).toEqual(["subscribe", "stream_read", { level: 5, message: "a stream to the window failed: the read failed", location: "roundup" }]);
});
