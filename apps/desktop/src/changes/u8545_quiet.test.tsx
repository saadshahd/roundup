import { screen, waitFor } from "@solidjs/testing-library";
import { expect, it, vi } from "vitest";
import type { FileComparison } from "@contracts/agent/FileComparison";
import { RpcError } from "../app/seam";
import { copy } from "./copy";
import { mountControl } from "./harness";
import { RETRY_AFTER_MS } from "./retries";
import { openChanges, openFile } from "./noteHarness";
import { calls, comparison, counted, drawn, drawnIn, fresh, openPaths, press, region, setUpView, text } from "./viewHarness";

setUpView();


const NEW = "pkg/src/new.ts";

const FILES = [NEW, "mod/b.ts"].map(path => counted(path, 1, 1));

const read = (path: string): FileComparison => comparison(path, { old: text("old", "one\ntwo\n"), new: text("new", "one\nthree\n") });

const tick = (ms = 80) => new Promise(resolve => setTimeout(resolve, ms));

const failing = (what: string) => () => { throw new RpcError(-32603, `failed: ${what}`); };

const treeOpen = async (prepare: (app: Awaited<ReturnType<typeof mountControl>>["app"]) => void, files = FILES) => {
  const mounted = await mountControl(() => ({ files }), fresh());

  mounted.app.handlers["agent.compareFile"] = ({ path }) => read(path);
  prepare(mounted.app);
  await openChanges();
  await screen.findByRole("region", { name: copy.changes });

  return mounted;
};

const queuedRetries = () => {
  const real = globalThis.setTimeout;
  const queued: (() => void)[] = [];

  vi.spyOn(globalThis, "setTimeout").mockImplementation((run, ms, ...rest) => {
    if (RETRY_AFTER_MS.some(each => each === ms)) {
      queued.push(() => run(...rest));

      // SAFETY: the view never reads a queued timer's handle; it only clears one it kept.
      return 0 as never;
    }

    return real(run, ms, ...rest);
  });

  return { queued, fire: () => queued.shift()?.() };
};

it("u8545a_a_failed_repeat_move_or_spot_check_draws_nothing", async () => {
  await treeOpen(app => {
    app.handlers["agent.repeatScan"] = failing("the scan could not read the Worktree");
    app.handlers["agent.spots"] = failing("the spots could not be read");
  });

  await openFile(NEW);
  await drawn(NEW);
  await tick();
  expect(screen.queryByText(/Couldn't (check|read)/)).toBeNull();
  expect(screen.queryByRole("button", { name: copy.retry })).toBeNull();
  expect(region().textContent).not.toContain(copy.repeatsPartial);
});

it("u8545a_a_failed_check_is_asked_again_twice_then_waits", async () => {
  const timers = queuedRetries();

  const { app } = await treeOpen(mounted => { mounted.handlers["agent.repeatScan"] = failing("the scan failed"); });

  await waitFor(() => expect(calls(app, "agent.repeatScan")).toBe(1));
  await waitFor(() => expect(timers.queued).toHaveLength(1));
  timers.fire();
  await waitFor(() => expect(calls(app, "agent.repeatScan")).toBe(2));
  await waitFor(() => expect(timers.queued).toHaveLength(1));
  timers.fire();
  await waitFor(() => expect(calls(app, "agent.repeatScan")).toBe(3));
  await tick(200);
  expect(timers.queued).toHaveLength(0);
  expect(calls(app, "agent.repeatScan")).toBe(3);
});

const lines = () => drawnIn().some(each => each.shadowRoot?.querySelector("[data-line]"));

it("u8545b_the_listing_and_first_diff_paint_before_a_check_starts", async () => {
  const files = Array.from({ length: 200 }, (_, index) => counted(`pkg/f${index}.ts`, 1, 1));
  const early: string[] = [];

  const asked = (method: string) => {
    if (!lines()) early.push(method);

    return new Promise<never>(() => undefined);
  };

  const { app } = await treeOpen(mounted => {
    mounted.handlers["agent.repeatScan"] = () => asked("agent.repeatScan");
    mounted.handlers["agent.spots"] = () => asked("agent.spots");
  }, files);

  await openFile("pkg/f0.ts");
  await drawn("pkg/f0.ts");
  await waitFor(() => expect(calls(app, "agent.repeatScan")).toBe(1));
  expect(early).toEqual([]);
});

it("u8545b_a_pending_check_does_not_hold_a_key", async () => {
  const { app } = await treeOpen(mounted => {
    mounted.handlers["agent.repeatScan"] = () => new Promise(() => undefined);
    mounted.handlers["agent.spots"] = () => new Promise(() => undefined);
  });

  await openFile(NEW);
  await drawn(NEW);
  await waitFor(() => expect(calls(app, "agent.repeatScan")).toBe(1));
  press("j");
  await waitFor(() => expect(openPaths()).toContain("mod/b.ts"));
});

it("u8545c_the_view_asks_the_listing_once_per_change", async () => {
  const { app } = await treeOpen(() => undefined);

  await openFile(NEW);
  await drawn(NEW);
  await tick(200);
  expect(calls(app, "agent.ownedChanges")).toBe(1);
  expect(calls(app, "agent.changedFiles")).toBe(0);
  expect(app.calls.filter(call => call.method === "agent.compareFile" && JSON.stringify(call.params).includes(NEW))).toHaveLength(1);
});
