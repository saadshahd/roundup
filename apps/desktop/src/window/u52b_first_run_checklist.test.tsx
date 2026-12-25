import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, expect, it, vi } from "vitest";
import { createFakeApp, type FakeApp } from "../testing/fakeApp";
import { RequestedApp } from "../testing/requestedApp";
import { ToastHost } from "../testing/toastHost";
import { copy } from "./copy";
import { copy as sharedCopy } from "../sharedCopy";
import { ChooseProject } from "./FirstRun";

afterEach(cleanup);

const CLAUDE = { path: "/Users/saad.shahd/.local/bin/claude", version: "2.1.346" };

const CORE_INSTALL = "curl -fsSL https://releases.herdr.dev/core/install.sh | sh";

const CORE = { version: "0.1.23", ready: null };

const mount = (setup: (app: FakeApp) => void = () => {}) => {
  const app = createFakeApp();
  app.claudeBinary = async () => CLAUDE;
  app.updateFacts = { roundup: null, core: CORE };
  app.ghStatus = async () => ({ signedIn: true });
  setup(app);

  render(() => <ToastHost><ChooseProject app={app} failure={null} onOpen={() => {}} onChoose={() => {}} /></ToastHost>);

  return app;
};


const claudeLine = (_: string, element: Element | null) => element?.tagName === "P" && element.textContent === copy.claudeBinary(CLAUDE.version, CLAUDE.path);

const row = async (name: string) => {
  const found = (await screen.findByText(name)).closest("li");

  if (!found) throw new Error(`${name} is not in a row`);

  return found;
};

const stateOf = async (name: string) => (await row(name)).dataset.state;

it("u52b_passing_rows_show_version_and_claude_path", async () => {
  mount(a => { a.updateFacts = { roundup: null, core: null }; });
  const claude = await row(sharedCopy.slashSource);
  expect(claude.dataset.state).toBe("pass");
  expect(claude.textContent).toContain(CLAUDE.version);
  expect(claude.textContent).toContain(CLAUDE.path);
  cleanup();
  mount(a => { a.claudeBinary = async () => null; });

  const core = await row(sharedCopy.herdrCore);
  expect(core.dataset.state).toBe("pass");
  expect(core.textContent).toContain(CORE.version);
  within(await row(copy.ghName)).getByText("signed in");
});

it("u52b_a_failing_required_row_shows_its_fix_and_copy_writes_only_that_command", async () => {
  const app = mount(a => { a.claudeBinary = async () => null; a.updateFacts = { roundup: null, core: null }; });
  const claude = await row(sharedCopy.slashSource);
  expect(claude.dataset.state).toBe("fail");
  within(claude).getByText("not found");
  within(claude).getByText("Install Claude Code, then press Check again.");
  expect(within(claude).queryByRole("button")).toBeNull();

  const core = await row(sharedCopy.herdrCore);
  within(core).getByText(CORE_INSTALL);
  fireEvent.click(within(core).getByRole("button", { name: /Copy/ }));
  await waitFor(() => expect(app.clipboardWrites).toEqual([CORE_INSTALL]));
});

it("u52b_a_failing_gh_shows_the_optional_row_and_gh_auth_login", async () => {
  const app = mount(a => { a.claudeBinary = async () => null; a.ghStatus = async () => ({ signedIn: false }); });
  const gh = await row(copy.ghName);
  expect(gh.dataset.state).toBe("optional");
  within(gh).getByText("not signed in (optional)");
  within(gh).getByText("PR chips and the Door's GitHub tools need it.");
  fireEvent.click(within(gh).getByRole("button", { name: /Copy/ }));
  await waitFor(() => expect(app.clipboardWrites).toEqual(["gh auth login"]));
});

it("u52b_gh_that_is_not_installed_reads_the_same", async () => {
  mount(a => { a.claudeBinary = async () => null; a.ghStatus = async () => null; });
  within(await row(copy.ghName)).getByText("not signed in (optional)");
});

it("u52c_both_required_rows_passing_leave_only_the_claude_line", async () => {
  mount(a => { a.ghStatus = async () => ({ signedIn: false }); });
  expect(await screen.findByText(claudeLine)).toBeTruthy();
  expect(screen.queryByText(copy.welcome)).toBeNull();
  expect(screen.queryByRole("button", { name: copy.checkAgain })).toBeNull();
  expect(screen.queryByText(copy.ghName)).toBeNull();
});

it("u52c_a_missing_gh_alone_shows_no_checklist", async () => {
  mount(a => { a.ghStatus = async () => null; });
  expect(await screen.findByText(claudeLine)).toBeTruthy();
  expect(screen.queryByRole("list", { name: copy.checksLabel })).toBeNull();
});

it("u52c_a_later_required_failure_brings_the_checklist_back", async () => {
  const app = mount();
  await screen.findByText(claudeLine);
  app.claudeBinary = async () => null;
  window.dispatchEvent(new Event("focus"));
  expect(await stateOf(sharedCopy.slashSource)).toBe("fail");
  expect(screen.queryByText(claudeLine)).toBeNull();
});

it("u52d_checks_run_at_launch_on_focus_and_on_check_again_only", async () => {
  const app = createFakeApp();
  app.updateFacts = { roundup: null, core: null };
  const claude = vi.spyOn(app, "claudeBinary");
  const updates = vi.spyOn(app, "updates");
  const gh = vi.spyOn(app, "ghStatus");
  render(() => <ToastHost><ChooseProject app={app} failure={null} onOpen={() => {}} onChoose={() => {}} /></ToastHost>);
  const counts = () => [claude.mock.calls.length, updates.mock.calls.length, gh.mock.calls.length];
  const again = await screen.findByRole("button", { name: copy.checkAgain });
  expect(counts()).toEqual([1, 1, 1]);
  window.dispatchEvent(new Event("focus"));
  await waitFor(() => expect(counts()).toEqual([2, 2, 2]));
  await waitFor(() => expect(again.getAttribute("aria-busy")).toBeNull());
  fireEvent.click(again);
  await waitFor(() => expect(counts()).toEqual([3, 3, 3]));
});

it("u52d_a_pending_run_ignores_a_second_trigger", async () => {
  const app = createFakeApp();
  app.updateFacts = { roundup: null, core: null };
  const release: (() => void)[] = [];
  const first = app.claudeBinary;
  app.claudeBinary = () => new Promise(resolve => { release.push(() => resolve(null)); });
  const claude = vi.spyOn(app, "claudeBinary");
  render(() => <ToastHost><ChooseProject app={app} failure={null} onOpen={() => {}} onChoose={() => {}} /></ToastHost>);
  await waitFor(() => expect(claude).toHaveBeenCalledTimes(1));
  window.dispatchEvent(new Event("focus"));
  window.dispatchEvent(new Event("focus"));
  expect(claude).toHaveBeenCalledTimes(1);
  release[0]?.();
  const again = await screen.findByRole("button", { name: copy.checkAgain });
  app.claudeBinary = first;
  fireEvent.click(again);
  await waitFor(() => expect(again.getAttribute("aria-busy")).toBeNull());
});

it("u52d_a_failed_read_fails_only_its_row", async () => {
  mount(a => { a.claudeBinary = async () => { throw new Error("boom"); }; });
  expect(await stateOf(sharedCopy.slashSource)).toBe("pending");
  expect(await stateOf(sharedCopy.herdrCore)).toBe("pass");
  expect(await stateOf(copy.ghName)).toBe("pass");
});

it("u9658a_first_run_with_missing_tools_recovers_on_focus", async () => {
  const app = createFakeApp();
  app.recentProjects = async () => ["/repos/one"];
  app.claudeBinary = async () => null;
  app.updateFacts = { roundup: null, core: null };
  const open = vi.spyOn(app, "openProject");
  render(() => <RequestedApp app={app} reducedMotion={() => true} clock={() => 0} />);
  expect(await stateOf(sharedCopy.herdrCore)).toBe("fail");
  app.claudeBinary = async () => CLAUDE;
  app.updateFacts = { roundup: null, core: CORE };
  window.dispatchEvent(new Event("focus"));
  expect(await screen.findByText(claudeLine)).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "/repos/one" }));
  await waitFor(() => expect(open.mock.calls).toEqual([["/repos/one"]]));
});

it("hm7589d_the_checklist_command_is_the_one_hm7589a_names", () => {
  const source = readFileSync(join(import.meta.dirname, "../../../../crates/terminal/src/error.rs"), "utf8");
  expect(source).toContain(`Install it with: ${copy.coreInstallCommand}"`);
});
