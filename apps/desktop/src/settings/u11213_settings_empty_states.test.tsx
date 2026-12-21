import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { INTERNAL_CODE, RpcError } from "../app/seam";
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

type Read = "pending" | "failed" | "empty";

const updates = async (read: Read, version: string) => {
  const app = createFakeApp();

  app.updateFacts = { roundup: { version, ready: null }, core: null };
  app.earlier = [];

  if (read === "pending") app.updateGate = new Promise<void>(() => {});

  if (read === "failed") app.earlierFailure = new RpcError(INTERNAL_CODE, "unreachable: no");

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

const phone = async (read: Read) => {
  const app = createFakeApp();

  app.handlers["phone.state"] = () => ({ on: true });
  app.handlers["phone.list"] = async () => {
    if (read === "pending") await new Promise(() => {});

    if (read === "failed") throw new RpcError(-32603, "unreachable: no");

    return [];
  };

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Phone" }));
  await screen.findByRole("list", { name: copy.phonesHeading });
};

it("u11213a_the_dev_channel_says_it_keeps_only_the_newest_build", async () => {
  await updates("empty", "0.1.0-dev.12");
  await screen.findByText(copy.devKeepsNewest);
  expect(screen.queryByText(copy.noEarlierVersions)).toBeNull();
});

it("u11213a_stable_with_no_older_version_still_says_none", async () => {
  await updates("empty", "0.1.0-alpha.32600");
  await screen.findByText(copy.noEarlierVersions);
  expect(screen.queryByText(copy.devKeepsNewest)).toBeNull();
});

it("u11213b_no_phone_line_waits_for_a_successful_read", async () => {
  await phone("pending");
  expect(screen.queryByText(copy.noPhones)).toBeNull();
  cleanup();

  await phone("failed");
  await screen.findByText(copy.phoneFailed);
  expect(screen.queryByText(copy.noPhones)).toBeNull();
  cleanup();

  await phone("empty");
  await screen.findByText(copy.noPhones);
});

const machines = async (read: Read) => {
  const app = createFakeApp();

  app.handlers["machine.list"] = async () => {
    if (read === "pending") await new Promise(() => {});

    if (read === "failed") throw new RpcError(-32603, "core_missing: herdr-core is missing");

    return { machines: [], version: "0.1.21" };
  };

  app.handlers["machine.sshHosts"] = () => [];

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });
  fireEvent.click(screen.getByText("Machines", { selector: '[role="tab"]' }));
  await screen.findByRole("list", { name: "Machines" });
};

const pages: { name: string; lines: string[]; open: (read: Read) => Promise<void> }[] = [
  { name: "Machines", lines: [copy.noOtherMachines], open: machines },
  { name: "Earlier versions", lines: [copy.noEarlierVersions, copy.devKeepsNewest], open: async read => { await updates(read, "0.1.0-alpha.32600"); } },
  { name: "Phone", lines: [copy.noPhones], open: phone },
];

it("u11213c_no_settings_empty_state_shows_while_its_read_is_pending_or_failed", async () => {
  const listed = pages.flatMap(page => page.lines);
  const empties = Object.entries(copy).filter(([key, value]) => /^no[A-Z]|KeepsNewest$/.test(key) && !(value instanceof Function)).map(([, value]) => String(value));

  expect(empties.filter(line => !listed.includes(line))).toEqual([]);

  for (const page of pages) {
    for (const read of ["pending", "failed"] as const) {
      await page.open(read);

      for (const line of page.lines) expect(screen.queryByText(line)).toBeNull();
      cleanup();
    }

    await page.open("empty");
    await waitFor(() => expect(page.lines.some(line => screen.queryByText(line) !== null)).toBe(true));
    cleanup();
  }
});
