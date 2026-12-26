import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { captureActions } from "../keys/registry";
import { callsTo, fakeEmulators } from "../terminal/paneHarness";
import { afterEach, expect, it } from "vitest";
import { App } from "../App";
import { WORKTREE } from "../changes/harness";
import { createFakeApp } from "../testing/fakeApp";
import { agent } from "../testing/nodes";

const getAnimations = Object.getOwnPropertyDescriptor(Element.prototype, "getAnimations");

afterEach(async () => {
  if (getAnimations) Object.defineProperty(Element.prototype, "getAnimations", getAnimations);
  else Reflect.deleteProperty(Element.prototype, "getAnimations");
  cleanup(); await new Promise(resolve => setTimeout(resolve)); localStorage.clear(); });

let emulators = fakeEmulators();

const started = async (shelfOpen = true, folded = false) => {
  if (folded) localStorage.setItem("roundup:viewer", JSON.stringify({ collapsed: true }));

  window.matchMedia ??= (query: string) => ({ matches: false, media: query, onchange: null, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {}, dispatchEvent: () => false });

  emulators = fakeEmulators();

  const app = createFakeApp();

  app.handlers["terminal.resize"] = () => null;
  app.opened.project = { name: "payments-api", path: "/repos/payments-api" };
  app.handlers["rail.tree"] = () => [agent("a", "working", "x", { name: "scout", worktree: WORKTREE }), agent("b", "done", "x", { name: "mason" })];
  app.handlers["agent.worktreeState"] = () => ({ ahead: 0, behind: 0, dirty: true });
  app.handlers["agent.changedFiles"] = () => ({ files: [{ path: "src/a.ts", status: "modified", line: 1, counts: null, blob: null }] });
  app.handlers["agent.ownedChanges"] = () => ({ groups: [{ repo: WORKTREE.path, checkout: WORKTREE.path, branch: WORKTREE.branch, base: "main", base_commit: "1111111", files: [{ path: "src/a.ts", status: "modified", line: 1, counts: null, blob: null }] }] });

  render(() => <App app={app} reducedMotion={() => false} createEmulator={emulators.factory} clock={() => 0} initialShelfOpen={shelfOpen} />);
  await screen.findByText("mason");

  return app;
};

const railFolded = () => document.querySelector(".rail")?.getAttribute("data-collapsed") === "true";

const benchOpen = () => document.querySelector(".shelf")?.getAttribute("data-open") === "true";

const sliding = () => Object.defineProperty(Element.prototype, "getAnimations", { configurable: true, value: () => [{ finished: new Promise(() => {}) }] });

const keyOpen = async () => {
  const action = await waitFor(() => {
    const found = captureActions(document.body).find(each => each.value === "action:leader:C");

    if (!found) throw new Error("leader.changes is not available");

    return found;
  });

  action.run();

  return screen.findByRole("region", { name: "Changes" });
};

const atRest = () => {
  expect(document.querySelector(".rail")?.hasAttribute("data-peek")).toBe(false);
  expect(document.querySelector(".window")?.getAttribute("data-shelf-animated")).toBe("false");
};

it("cf1c_a_key_opens_and_closes_changes_with_no_slide", async () => {
  await started();
  sliding();
  fireEvent.click(await screen.findByText("scout"));

  const view = await keyOpen();

  await waitFor(() => expect(railFolded()).toBe(true));
  expect(benchOpen()).toBe(false);
  atRest();

  fireEvent.keyDown(view, { key: "Escape" });
  await waitFor(() => expect(view.isConnected).toBe(false));
  await waitFor(() => expect(railFolded()).toBe(false));
  expect(benchOpen()).toBe(true);
  atRest();
});

it("cf1d_a_terminal_under_changes_keeps_its_size", async () => {
  const app = await started();

  fireEvent.click(await screen.findByText("scout"));
  await waitFor(() => expect(callsTo(app, "terminal.resize").length).toBeGreaterThan(0));

  const before = callsTo(app, "terminal.resize").length;
  const fits = () => [...emulators.made.values()].reduce((sum, each) => sum + each.fits, 0);
  const view = await keyOpen();
  const fitted = fits();

  window.dispatchEvent(new Event("resize"));
  await new Promise(resolve => setTimeout(resolve, 50));
  expect(fits()).toBe(fitted);
  expect(callsTo(app, "terminal.resize").length).toBe(before);

  fireEvent.keyDown(view, { key: "Escape" });
  await waitFor(() => expect(view.isConnected).toBe(false));
  await new Promise(resolve => setTimeout(resolve, 50));
  expect(callsTo(app, "terminal.resize").length).toBe(before);

  const again = await keyOpen();

  for (const each of emulators.made.values()) each.size = { cols: each.size.cols + 20, rows: each.size.rows };

  window.dispatchEvent(new Event("resize"));
  await new Promise(resolve => setTimeout(resolve, 50));
  expect(callsTo(app, "terminal.resize").length).toBe(before);

  fireEvent.keyDown(again, { key: "Escape" });
  await waitFor(() => expect(again.isConnected).toBe(false));
  await waitFor(() => expect(callsTo(app, "terminal.resize").length).toBe(before + 1));
});

it("cf1e_close_by_the_pointer_cuts_once_and_restores_the_sidebars", async () => {
  await started();
  fireEvent.click(await screen.findByText("scout"));

  const view = await keyOpen();

  await waitFor(() => expect(railFolded()).toBe(true));
  fireEvent.click(screen.getByRole("button", { name: "Close changes" }));
  await waitFor(() => expect(view.isConnected).toBe(false));
  await waitFor(() => expect(railFolded()).toBe(false));
  expect(benchOpen()).toBe(true);
});
