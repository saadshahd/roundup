import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { INTERNAL_CODE, RpcError, type EarlierVersion } from "../app/seam";
import { createUpdates, UpdatesProvider } from "../state/updates";
import { useBrowserStorage } from "../state/storage";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";
import { AppSettings } from "./AppSettings";
import { copy } from "./copy";

beforeEach(() => {
  window.localStorage.clear();
  useBrowserStorage(window.localStorage);
});

afterEach(cleanup);

const versions = (count: number): EarlierVersion[] =>
  Array.from({ length: count }, (_, index) => ({ version: `0.1.0-alpha.${32500 - index}`, date: "2026-12-16", dataNewer: false }));

const mount = async (earlier: EarlierVersion[], feed = true) => {
  const app = createFakeApp();

  app.updateFacts = { roundup: feed ? { version: "0.1.0-alpha.32600", ready: null } : null, core: null };
  app.earlier = earlier;
  render(() => (
    <ToastHost>
      <UpdatesProvider value={createUpdates(app)}>
        <AppSettings app={app} project={() => "/p"} />
      </UpdatesProvider>
    </ToastHost>
  ));
  await Promise.resolve();
  window.dispatchEvent(new CustomEvent("open-app-settings", { detail: "updates" }));
  await screen.findByLabelText("Settings", { selector: "section" });

  return app;
};

const group = () => within(screen.getByRole("group", { name: copy.earlierVersions }));

const installs = () => group().getAllByRole("button", { name: copy.install });

const nth = (index: number) => installs().find((_, at) => at === index) ?? screen.getByRole("button", { name: copy.install });

const rows = () => group().queryAllByRole("group").map(row => row.getAttribute("aria-label"));

it("u10408a_the_page_lists_only_older_versions_newest_first_five_then_show_more", async () => {
  await mount(versions(17));
  await screen.findByRole("group", { name: copy.earlierVersions });
  await waitFor(() => expect(rows()).toHaveLength(5));
  expect(rows()[0]).toBe("roundup 0.1.0-alpha.32500");
  expect(group().getAllByRole("button", { name: copy.install })).toHaveLength(5);

  fireEvent.click(group().getByRole("button", { name: copy.showMore }));
  await waitFor(() => expect(rows()).toHaveLength(15));
  fireEvent.click(group().getByRole("button", { name: copy.showMore }));
  await waitFor(() => expect(rows()).toHaveLength(17));
  expect(group().queryByRole("button", { name: copy.showMore })).toBeNull();
});

it("u10408a_a_build_with_no_alpha_feed_shows_no_earlier_versions", async () => {
  const app = await mount(versions(3), false);

  expect(screen.queryByRole("group", { name: copy.earlierVersions })).toBeNull();
  expect(app.earlierReads).toBe(0);
});

it("u10408b_the_group_shows_looking_then_rows_or_none_older", async () => {
  let release = () => {};

  const app = createFakeApp();

  app.updateFacts = { roundup: { version: "0.1.0-alpha.32600", ready: null }, core: null };
  app.updateGate = new Promise<void>(resolve => { release = resolve; });
  render(() => (
    <ToastHost>
      <UpdatesProvider value={createUpdates(app)}>
        <AppSettings app={app} project={() => "/p"} />
      </UpdatesProvider>
    </ToastHost>
  ));
  await Promise.resolve();
  window.dispatchEvent(new CustomEvent("open-app-settings", { detail: "updates" }));
  await screen.findByLabelText("Settings", { selector: "section" });
  await waitFor(() => expect(group().getByRole("status").getAttribute("aria-label")).toBe(copy.looking));
  expect(rows()).toHaveLength(0);
  release();
  await screen.findByText(copy.noEarlierVersions);
});

it("u10408b_a_failed_read_is_a_failure_toast_and_keeps_the_last_list", async () => {
  const app = await mount(versions(2));

  await waitFor(() => expect(rows()).toHaveLength(2));
  app.earlierFailure = new RpcError(INTERNAL_CODE, "unreachable: no");
  app.emitUpdates({ roundup: { version: "0.1.0-alpha.32601", ready: null }, core: null });
  await screen.findByText(copy.earlierFailed);
  expect(rows()).toHaveLength(2);
  expect(app.earlierReads).toBe(2);
});

it("u10408c_install_opens_the_confirm_and_cancel_or_escape_installs_nothing", async () => {
  const app = await mount(versions(2));

  await waitFor(() => expect(rows()).toHaveLength(2));
  fireEvent.click(nth(0));
  const dialog = await screen.findByRole("dialog", { name: copy.goBackTitle("0.1.0-alpha.32500") });

  fireEvent.click(within(dialog).getByRole("button", { name: copy.cancel }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(nth(0));
  fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(app.earlierInstalls).toEqual([]);
});

it("u10408c_go_back_installs_the_picked_version", async () => {
  const app = await mount(versions(2));

  await waitFor(() => expect(rows()).toHaveLength(2));
  fireEvent.click(nth(1));
  fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: copy.goBack }));
  await waitFor(() => expect(app.earlierInstalls).toEqual(["0.1.0-alpha.32499"]));
});

it("u10408e_a_pending_pick_is_busy_with_progress_and_disables_every_other_install", async () => {
  let release = () => {};

  const app = await mount(versions(2));

  await waitFor(() => expect(rows()).toHaveLength(2));
  app.updateGate = new Promise<void>(resolve => { release = resolve; });
  fireEvent.click(nth(0));
  fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: copy.goBack }));
  await waitFor(() => expect(group().getByText(copy.updating).closest("button")?.getAttribute("aria-busy")).toBe("true"));
  app.emitUpdateProgress({ downloaded: 12e6, total: 40e6, stage: "downloading" });
  expect((await screen.findAllByText("Downloading 12 of 40 MB")).length).toBeGreaterThan(0);
  const other = nth(0);

  expect(other.hasAttribute("disabled") || other.getAttribute("aria-disabled") === "true").toBe(true);
  fireEvent.click(other);
  expect(app.earlierInstalls).toHaveLength(1);
  release();
  await waitFor(() => expect(group().getAllByRole("button", { name: copy.install })).toHaveLength(2));
});

it("u10408e_a_failed_pick_shows_the_kind_sentence_and_returns_the_button", async () => {
  const app = await mount(versions(1));

  await waitFor(() => expect(rows()).toHaveLength(1));
  app.earlierInstallFailure = new RpcError(INTERNAL_CODE, "signature: the update's signature did not match");
  fireEvent.click(group().getByRole("button", { name: copy.install }));
  fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: copy.goBack }));
  await screen.findByText(copy.updateFailures.signature);
  expect(group().getByRole("button", { name: copy.install })).toBeTruthy();
});

it("u10408f_a_row_below_the_data_schema_has_no_button_and_says_why", async () => {
  const app = await mount([{ version: "0.1.0-alpha.32500", date: "2026-12-16", dataNewer: true }]);

  await screen.findByText(copy.dataNewer);
  expect(group().queryByRole("button", { name: copy.install })).toBeNull();
  expect(app.earlierInstalls).toEqual([]);
});

it("u10408d_the_list_drops_the_picked_version_and_newer_ones", async () => {
  const app = await mount(versions(3));

  await waitFor(() => expect(rows()).toHaveLength(3));
  app.earlier = versions(3).slice(1);
  app.emitUpdates({ roundup: { version: "0.1.0-alpha.32500", ready: null }, core: null });
  await waitFor(() => expect(rows()).toEqual(["roundup 0.1.0-alpha.32499", "roundup 0.1.0-alpha.32498"]));
});
