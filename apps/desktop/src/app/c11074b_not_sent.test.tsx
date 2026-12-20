import { cleanup, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { copy } from "../continuation/copy";
import { RequestedApp as App } from "../testing/requestedApp";
import { createFakeApp } from "../testing/fakeApp";
import { outcomeOf, RpcError } from "./seam";

const NOT_SENT = Number(/NOT_SENT: i64 = (-?\d+);/.exec(readFileSync("../../crates/rpc/src/error.rs", "utf8"))?.[1]);

const rawWords = /connection is already closed|request was not sent/i;

afterEach(cleanup);

it("c11074b_every_rpc_code_has_copy", () => {
  expect(copy.rpcFailure(NOT_SENT)).not.toBe(copy.rpcFailure(1));
  expect(copy.rpcFailure(NOT_SENT)).not.toMatch(rawWords);
  expect(outcomeOf(new RpcError(NOT_SENT, "the connection is already closed; the request was not sent"))).toBe("failed");
});

it("c11074b_a_not_sent_read_recovers_after_reopen", async () => {
  const app = createFakeApp();
  app.opened.project = { name: "payments-api", path: "/p" };
  app.handlers["terminal.list"] = () => [];
  let reads = 0;
  app.handlers["rail.tree"] = () => {
    if (++reads === 1) throw new RpcError(NOT_SENT, "the connection is already closed; the request was not sent");

    return [];
  };

  const { container } = render(() => <App app={app} reducedMotion={() => false} clock={() => 0} />);

  await waitFor(() => expect(reads).toBeGreaterThanOrEqual(2), { timeout: 5000 });
  await waitFor(() => expect(container.querySelector(".pane")).not.toBeNull());
  expect(container.querySelector("[role=alert]:not([data-ui-sdk-announcer])")).toBeNull();
  expect(screen.queryByText(rawWords)).toBeNull();
});

it("c11074b_a_not_sent_mutation_is_not_replayed", async () => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [];
  let calls = 0;
  app.handlers["terminal.list"] = () => {
    calls++;
    throw new RpcError(NOT_SENT, "the connection is already closed; the request was not sent");
  };

  const thrown = await app.rpc("terminal.list", null).then(() => null, (error: RpcError) => error);

  expect(thrown && outcomeOf(thrown)).toBe("failed");

  expect(calls).toBe(1);
});
