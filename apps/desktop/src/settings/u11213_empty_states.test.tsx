import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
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

const failure = new RpcError(INTERNAL_CODE, "unreachable: no");

const older: EarlierVersion[] = [{ version: "0.1.0-alpha.32500", date: "2026-12-16", dataNewer: false }];

const mountUpdates = async (app: ReturnType<typeof createFakeApp>) => {
  app.updateFacts = { roundup: { version: "0.1.0-alpha.32600", ready: null }, core: null };
  render(() => <ToastHost><UpdatesProvider value={createUpdates(app)}><AppSettings app={app} project={() => "/p"} /></UpdatesProvider></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new CustomEvent("open-app-settings", { detail: "updates" }));
  await screen.findByLabelText("Settings", { selector: "section" });
};

const openPage = async (app: ReturnType<typeof createFakeApp>, tab: string) => {
  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: tab }));
};

const pending = () => {
  let release = () => {};

  const gate = new Promise<void>(resolve => { release = resolve; });

  return { gate, release };
};

it("u11213a_the_dev_channel_says_it_keeps_only_the_newest_build", async () => {
  const app = createFakeApp();

  app.channel = "Dev";
  await mountUpdates(app);
  await screen.findByText(copy.devKeepsNewest);
  expect(screen.queryByText(copy.noEarlierVersions)).toBeNull();
});

it("u11213a_stable_keeps_its_list_and_never_shows_the_dev_line", async () => {
  const listed = createFakeApp();

  listed.earlier = older;
  await mountUpdates(listed);
  await screen.findByRole("group", { name: "roundup 0.1.0-alpha.32500" });
  expect(screen.queryByText(copy.devKeepsNewest)).toBeNull();
  cleanup();

  await mountUpdates(createFakeApp());
  await screen.findByText(copy.noEarlierVersions);
  expect(screen.queryByText(copy.devKeepsNewest)).toBeNull();
});

it("u11213b_no_phone_is_signed_in_waits_for_a_successful_empty_read", async () => {
  const app = createFakeApp();
  const { gate, release } = pending();

  app.handlers["phone.state"] = () => ({ on: true });
  app.handlers["phone.list"] = async () => {
    await gate;

    return [];
  };

  await openPage(app, "Phone");
  await screen.findByRole("list", { name: copy.phonesHeading });
  expect(screen.queryByText(copy.noPhones)).toBeNull();
  release();
  await screen.findByText(copy.noPhones);
});

it("u11213b_a_failed_phone_read_shows_its_toast_and_no_empty_line", async () => {
  const app = createFakeApp();

  app.handlers["phone.state"] = () => ({ on: true });
  app.handlers["phone.list"] = () => { throw failure; };

  await openPage(app, "Phone");
  await screen.findByText(copy.phoneFailed);
  expect(screen.queryByText(copy.noPhones)).toBeNull();
});

it("u11213c_no_settings_empty_state_shows_while_its_read_is_pending_or_failed", async () => {
  const guarded = ["noPhones", "noOtherMachines", "noEarlierVersions", "noLimit", "noSettingsPage", "noSettingsControl"];

  expect(Object.keys(copy).filter(key => /^no[A-Z]/.test(key)).sort()).toEqual(guarded.sort());

  const phone = createFakeApp();
  const phoneGate = pending();

  phone.handlers["phone.state"] = () => ({ on: true });
  phone.handlers["phone.list"] = async () => { await phoneGate.gate; throw failure; };

  await openPage(phone, "Phone");
  await screen.findByRole("list", { name: copy.phonesHeading });
  expect(screen.queryByText(copy.noPhones)).toBeNull();
  phoneGate.release();
  await screen.findByText(copy.phoneFailed);
  expect(screen.queryByText(copy.noPhones)).toBeNull();
  cleanup();

  const machines = createFakeApp();
  const machineGate = pending();

  machines.handlers["machine.sshHosts"] = () => [];
  machines.handlers["machine.list"] = async () => { await machineGate.gate; throw failure; };

  await openPage(machines, "Machines");
  await screen.findByRole("list", { name: "Machines" });
  expect(screen.queryByText(copy.noOtherMachines)).toBeNull();
  machineGate.release();
  await waitFor(() => expect(screen.queryByText(copy.machineNotConnected)).not.toBeNull());
  expect(screen.queryByText(copy.noOtherMachines)).toBeNull();
  cleanup();

  const updates = createFakeApp();
  const updateGate = pending();

  updates.updateGate = updateGate.gate;
  updates.earlierFailure = failure;

  await mountUpdates(updates);
  await screen.findByRole("group", { name: copy.earlierVersions });
  expect(screen.queryByText(copy.noEarlierVersions)).toBeNull();
  updateGate.release();
  await screen.findByText(copy.earlierFailed);
  expect(screen.queryByText(copy.noEarlierVersions)).toBeNull();
  expect(screen.queryByText(copy.devKeepsNewest)).toBeNull();
});
