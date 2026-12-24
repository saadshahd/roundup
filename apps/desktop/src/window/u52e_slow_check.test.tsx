import { cleanup, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { createFakeApp, type FakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";
import { copy } from "./copy";
import { copy as sharedCopy } from "../sharedCopy";
import { ChooseProject } from "./FirstRun";

afterEach(cleanup);

const PATH = "/Users/ada/.local/bin/claude";

const mount = (setup: (app: FakeApp) => void) => {
  const app = createFakeApp();
  app.updateFacts = { roundup: null, core: { version: "0.1.23", ready: null } };
  setup(app);

  render(() => <ToastHost><ChooseProject app={app} failure={null} onOpen={() => {}} onChoose={() => {}} /></ToastHost>);

  return app;
};

const row = async (name: string) => {
  const found = (await screen.findByText(name)).closest("li");

  if (!found) throw new Error(`${name} is not in a row`);

  return found;
};

it("u52e_a_found_claude_without_a_version_reads_checking_never_not_found", async () => {
  mount(app => {
    app.claudeBinary = async () => ({ path: PATH, version: null });
    app.ghStatus = async () => ({ signedIn: null });
  });
  const claude = await row(sharedCopy.slashSource);
  expect(claude.dataset.state).toBe("pending");
  expect(claude.textContent).toContain(copy.pending);
  expect(claude.textContent).toContain(PATH);
  expect(claude.textContent).not.toContain(copy.notFound);
  expect(claude.textContent).not.toContain(copy.claudeFix);
  expect(screen.queryByRole("button", { name: new RegExp(copy.copyFix) })).toBeNull();
  expect(screen.queryByText(/Install Claude Code…/)).toBeNull();
  expect((screen.getByRole("button", { name: copy.checkAgain }) as HTMLButtonElement).disabled).toBe(false);
});

it("u52e_a_late_version_fills_the_row_without_check_again", async () => {
  let version: string | null = null;
  const app = mount(a => {
    a.claudeBinary = async () => ({ path: PATH, version });
    a.ghStatus = async () => ({ signedIn: version === null ? null : true });
  });
  expect((await row(sharedCopy.slashSource)).dataset.state).toBe("pending");
  version = "2.1.346";
  app.factsChanged();
  await waitFor(() => expect(screen.queryByText(copy.claudeBinary("2.1.346", "~/.local/bin/claude"))).not.toBeNull());
  expect(screen.queryByText(copy.pending)).toBeNull();
});

it("u52e_a_null_claude_still_says_not_found_and_how_to_install", async () => {
  mount(app => { app.claudeBinary = async () => null; });
  const claude = await row(sharedCopy.slashSource);
  expect(claude.dataset.state).toBe("fail");
  expect(within(claude).queryByText(copy.notFound)).not.toBeNull();
  expect(within(claude).queryByText(copy.claudeFix)).not.toBeNull();
});

it("u52e_a_pending_gh_never_reads_not_signed_in", async () => {
  mount(app => {
    app.claudeBinary = async () => null;
    app.ghStatus = async () => ({ signedIn: null });
  });
  const gh = await row(copy.ghName);
  expect(gh.dataset.state).toBe("pending");
  expect(gh.textContent).toContain(copy.pending);
  expect(gh.textContent).not.toContain(copy.ghNotSignedIn);
  expect(within(gh).queryByText(copy.ghAuthCommand)).toBeNull();
});
