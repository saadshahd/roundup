import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { INTERNAL_CODE, RpcError, type UpdateFacts } from "../app/seam";
import { createUpdates, UpdatesProvider } from "../state/updates";
import { useBrowserStorage } from "../state/storage";
import { createFakeApp } from "../testing/fakeApp";
import { AppSettings } from "./AppSettings";
import { copy } from "./copy";
import { ToastHost } from "../testing/toastHost";

const toasts = () => within(screen.getByRole("region", { name: "Updates" }));

beforeEach(() => {
  window.localStorage.clear();
  useBrowserStorage(window.localStorage);
});

afterEach(cleanup);

const BOTH_READY: UpdateFacts = {
  roundup: { version: "0.4.0", ready: "0.5.0" },
  core: { version: "0.1.21", ready: "0.1.22" },
};

const mount = async (facts: UpdateFacts, page?: "updates") => {
  const app = createFakeApp();

  app.updateFacts = facts;
  render(() => (
    <ToastHost>
      <UpdatesProvider value={createUpdates(app)}>
        <AppSettings app={app} project={() => "/p"} />
      </UpdatesProvider>
    </ToastHost>
  ));
  await Promise.resolve();
  window.dispatchEvent(new CustomEvent("open-app-settings", { detail: page }));
  await screen.findByLabelText("Settings", { selector: "section" });

  return app;
};

const row = (name: string) => within(screen.getByRole("group", { name }));

const button = (name: string) => row(name).queryAllByRole("button");

it("u7208a_updates_page_shows_both_rows_with_their_state", async () => {
  const app = await mount(BOTH_READY, "updates");
  const tab = screen.getByRole("tab", { name: copy.settingsUpdates });

  expect(tab.getAttribute("aria-selected")).toBe("true");
  expect(
    await row(copy.roundup).findByText(copy.updateName(copy.roundup, "0.4.0")),
  ).toBeTruthy();
  expect(
    row(copy.roundup).getByText(copy.updateReady("0.5.0", copy.settingsAgents)),
  ).toBeTruthy();
  expect(button(copy.roundup)).toHaveLength(1);
  expect(
    row(copy.herdrCore).getByText(
      copy.updateReady("0.1.22", copy.updateKeepsTerminals),
    ),
  ).toBeTruthy();
  expect(button(copy.herdrCore)).toHaveLength(1);
  expect(screen.getByText(copy.lookForUpdatesHint)).toBeTruthy();

  app.emitUpdates({ roundup: { version: "0.5.0", ready: null }, core: null });
  await waitFor(() =>
    expect(row(copy.roundup).getByText(copy.upToDate)).toBeTruthy(),
  );
  expect(button(copy.roundup)).toHaveLength(0);
  expect(row(copy.herdrCore).getByText(copy.updateNotFound)).toBeTruthy();
  expect(button(copy.herdrCore)).toHaveLength(0);

  app.emitUpdates({ roundup: null, core: { version: "0.1.22", ready: null } });
  await waitFor(() =>
    expect(screen.queryByRole("group", { name: copy.roundup })).toBeNull(),
  );
  expect(row(copy.herdrCore).getByText(copy.upToDate)).toBeTruthy();
});

it("u7208a_search_finds_each_update_row_with_its_button", async () => {
  await mount(BOTH_READY);
  const search = await screen.findByRole("searchbox");

  fireEvent.input(search, { target: { value: "herdr-core" } });
  expect(
    await screen.findByRole("button", { name: copy.updateCore }),
  ).toBeTruthy();
  expect(
    screen.queryAllByRole("button", { name: copy.updateRoundup }),
  ).toHaveLength(0);

  fireEvent.input(search, { target: { value: "roundup" } });
  expect(
    await screen.findByRole("button", { name: copy.updateRoundup }),
  ).toBeTruthy();
});

it("u7208b_a_failed_install_shows_its_cause_and_keeps_the_button", async () => {
  const app = await mount(BOTH_READY, "updates");
  const press = await screen.findByRole("button", { name: copy.updateRoundup });
  const cutOff = new RpcError(INTERNAL_CODE, "broke_off: the download broke off");
  let installs = 0;
  let finish!: () => void;

  app.installUpdate = () => {
    installs += 1;

    return new Promise<void>((resolve) => {
      finish = resolve;
    });
  };

  fireEvent.click(press);
  await waitFor(() => expect(press.getAttribute("aria-busy")).toBe("true"));
  expect(installs).toBe(1);

  finish();
  await waitFor(() => expect(press.matches("[aria-busy]")).toBe(false));

  app.installUpdate = async () => {
    installs += 1;

    throw cutOff;
  };

  fireEvent.click(press);
  expect(await waitFor(() => toasts().getByText(copy.updateFailures.broke_off))).toBeTruthy();
  expect(screen.queryByText(cutOff.message)).toBeNull();
  expect(installs).toBe(2);
  expect(press.matches("[aria-busy]")).toBe(false);
  expect(
    row(copy.roundup).getByText(copy.updateReady("0.5.0", copy.settingsAgents)),
  ).toBeTruthy();
});

it("u7208b_a_pending_install_shows_updating_and_its_progress_and_ignores_a_second_click", async () => {
  const app = await mount(BOTH_READY, "updates");
  const press = await screen.findByRole("button", { name: copy.updateRoundup });
  let finish!: () => void;

  app.updateGate = new Promise<void>((resolve) => { finish = resolve; });
  fireEvent.click(press);
  fireEvent.click(press);
  await waitFor(() => expect(press.getAttribute("aria-busy")).toBe("true"));
  expect(screen.getByText("Updating…").closest("button")).toBe(press);
  expect(app.updateInstalls).toBe(1);

  const mb = 1_000_000;

  app.emitUpdateProgress({ downloaded: 12 * mb, total: 40 * mb, stage: "downloading" });
  const line = await screen.findByLabelText(copy.updateDownloading(12 * mb, 40 * mb));

  expect(line.getAttribute("aria-label")?.match(/\d+/g)?.map(Number)).toEqual([12, 40]);
  app.emitUpdateProgress({ downloaded: 40_000_000, total: 40_000_000, stage: "installing" });
  expect(await screen.findByLabelText(copy.updateInstalling)).toBeTruthy();

  finish();
  await waitFor(() => expect(press.matches("[aria-busy]")).toBe(false));
  expect(screen.queryByText(copy.updateInstalling)).toBeNull();
  expect(screen.getByRole("button", { name: copy.updateRoundup })).toBe(press);
});

it("u7208c_a_pending_core_update_shows_updating_and_ignores_a_second_click", async () => {
  const app = await mount(BOTH_READY, "updates");
  const press = await screen.findByRole("button", { name: copy.updateCore });
  let finish!: () => void;

  app.updateGate = new Promise<void>((resolve) => { finish = resolve; });
  fireEvent.click(press);
  fireEvent.click(press);
  await waitFor(() => expect(press.getAttribute("aria-busy")).toBe("true"));
  expect(screen.getByText("Updating…").closest("button")).toBe(press);
  expect(app.coreUpdates).toBe(1);

  finish();
  await waitFor(() => expect(screen.queryByRole("button", { name: copy.updateCore })).toBeNull());
});

it("u7208c_the_core_row_shows_the_new_version_or_the_failure", async () => {
  const app = await mount(BOTH_READY, "updates");
  const noSpace = new RpcError(INTERNAL_CODE, "no space left on device");

  app.coreUpdateFailure = noSpace;
  fireEvent.click(await screen.findByRole("button", { name: copy.updateCore }));
  expect(await waitFor(() => toasts().getByText(noSpace.message))).toBeTruthy();
  expect(
    row(copy.herdrCore).getByRole("button", { name: copy.updateCore }),
  ).toBeTruthy();
  expect(
    row(copy.herdrCore).getByText(copy.updateName(copy.herdrCore, "0.1.21")),
  ).toBeTruthy();

  app.coreUpdateFailure = null;
  fireEvent.click(
    row(copy.herdrCore).getByRole("button", { name: copy.updateCore }),
  );
  expect(
    await row(copy.herdrCore).findByText(
      copy.updateName(copy.herdrCore, "0.1.22"),
    ),
  ).toBeTruthy();
  expect(row(copy.herdrCore).getByText(copy.upToDate)).toBeTruthy();
  expect(button(copy.herdrCore)).toHaveLength(0);
  expect(screen.queryByText(noSpace.message)).toBeNull();
  expect(app.coreUpdates).toBe(2);
});

it("u7208f_the_updates_payload_shows_the_updates_page", async () => {
  await mount(BOTH_READY);
  fireEvent.click(await screen.findByRole("tab", { name: "Terminal" }));
  fireEvent.input(await screen.findByRole("searchbox"), {
    target: { value: "font" },
  });
  await screen.findByRole("list", { name: "Search results" });

  window.dispatchEvent(
    new CustomEvent("open-app-settings", { detail: "updates" }),
  );
  expect(
    await screen.findByRole("button", { name: copy.updateRoundup }),
  ).toBeTruthy();
  expect(
    screen
      .getByRole("tab", { name: copy.settingsUpdates })
      .getAttribute("aria-selected"),
  ).toBe("true");
  expect(screen.getByRole("searchbox")).toHaveProperty("value", "");
});

it("u7208g_the_check_button_shows_the_result_and_ignores_a_press_while_busy", async () => {
  const app = await mount({ roundup: { version: "0.4.0", ready: null }, core: { version: "0.1.21", ready: null } }, "updates");
  const press = await screen.findByRole("button", { name: copy.checkForUpdates });
  let release!: () => void;

  app.updateGate = new Promise<void>((resolve) => { release = resolve; });
  app.updateCheckFacts = BOTH_READY;

  fireEvent.click(press);
  await waitFor(() => expect(press.getAttribute("aria-busy")).toBe("true"));
  fireEvent.click(press);
  expect(app.updateChecks).toBe(1);

  release();
  await waitFor(() => expect(press.matches("[aria-busy]")).toBe(false));
  expect(
    await waitFor(() => row(copy.roundup).getByText(copy.updateReady("0.5.0", copy.settingsAgents))),
  ).toBeTruthy();
  expect(app.updateChecks).toBe(1);
});

it("u7208g_a_failed_check_is_a_failure_toast", async () => {
  const app = await mount(BOTH_READY, "updates");
  const press = await screen.findByRole("button", { name: copy.checkForUpdates });

  app.updateCheckFailure = new RpcError(INTERNAL_CODE, "the herdr-core release feed could not be reached");
  fireEvent.click(press);

  expect(
    await waitFor(() => toasts().getByText(copy.updateCheckFailed)),
  ).toBeTruthy();
  expect(press.matches("[aria-busy]")).toBe(false);
  expect(row(copy.roundup).getByText(copy.updateReady("0.5.0", copy.settingsAgents))).toBeTruthy();
});

const looking = () => screen.getByRole("switch", { name: copy.lookForUpdates });

const pressLooking = async (to: "true" | "false") => {
  fireEvent.click(looking());
  await waitFor(() => expect(looking().getAttribute("aria-checked")).toBe(to));
};

const mountUpdates = (facts: UpdateFacts) => {
  const app = createFakeApp();

  app.updateFacts = facts;

  const view = () => render(() => (
    <ToastHost>
      <UpdatesProvider value={createUpdates(app)}>
        <AppSettings app={app} project={() => "/p"} />
      </UpdatesProvider>
    </ToastHost>
  ));

  return { app, view };
};

const openUpdates = async () => {
  await Promise.resolve();
  window.dispatchEvent(new CustomEvent("open-app-settings", { detail: "updates" }));
  await screen.findByLabelText("Settings", { selector: "section" });
  await screen.findByRole("switch", { name: copy.lookForUpdates });
};

it("u7208h_the_switch_defaults_on_keeps_its_value_and_swaps_the_line", async () => {
  const { view } = mountUpdates(BOTH_READY);

  view();
  await openUpdates();
  expect(looking().getAttribute("aria-checked")).toBe("true");
  expect(screen.getByText(copy.lookForUpdatesHint)).toBeTruthy();

  await pressLooking("false");
  expect(screen.getByText(copy.updatesOff)).toBeTruthy();
  expect(screen.queryByText(copy.lookForUpdatesHint)).toBeNull();

  cleanup();
  view();
  await openUpdates();
  expect(looking().getAttribute("aria-checked")).toBe("false");
  expect(screen.getByText(copy.updatesOff)).toBeTruthy();
});

it("u7208h_search_finds_the_switch", async () => {
  await mount(BOTH_READY);

  fireEvent.input(await screen.findByRole("searchbox"), { target: { value: "Look for updates" } });
  expect(await screen.findByRole("switch", { name: copy.lookForUpdates })).toBeTruthy();
});

it("u7208h_the_webview_tells_the_app_at_start_and_on_each_change", async () => {
  const { app, view } = mountUpdates(BOTH_READY);

  view();
  await openUpdates();
  await waitFor(() => expect(app.updateLooks).toEqual([true]));

  await pressLooking("false");
  await waitFor(() => expect(app.updateLooks).toEqual([true, false]));

  await pressLooking("true");
  await waitFor(() => expect(app.updateLooks).toEqual([true, false, true]));
});

it("u7208i_off_removes_the_ready_text_and_buttons", async () => {
  const { app, view } = mountUpdates(BOTH_READY);

  view();
  await openUpdates();
  await pressLooking("false");
  app.emitUpdates({ roundup: { version: "0.4.0", ready: null }, core: { version: "0.1.21", ready: null } });

  await waitFor(() => expect(row(copy.roundup).getByText(copy.upToDate)).toBeTruthy());
  expect(row(copy.roundup).getByText(copy.updateName(copy.roundup, "0.4.0"))).toBeTruthy();
  expect(row(copy.herdrCore).getByText(copy.updateName(copy.herdrCore, "0.1.21"))).toBeTruthy();
  expect(screen.queryByText(/is ready/)).toBeNull();
  expect(button(copy.roundup)).toHaveLength(0);
  expect(button(copy.herdrCore)).toHaveLength(0);
});

it("u7208j_check_while_off_shows_the_result_and_raises_no_toast", async () => {
  const { app, view } = mountUpdates({ roundup: { version: "0.4.0", ready: null }, core: { version: "0.1.21", ready: null } });

  app.updateCheckFacts = BOTH_READY;
  view();
  await openUpdates();
  await pressLooking("false");

  fireEvent.click(screen.getByRole("button", { name: copy.checkForUpdates }));

  expect(await row(copy.roundup).findByText(copy.updateReady("0.5.0", copy.settingsAgents))).toBeTruthy();
  expect(row(copy.herdrCore).getByRole("button", { name: copy.updateCore })).toBeTruthy();
  expect(screen.getByText(copy.updatesOff)).toBeTruthy();
});
