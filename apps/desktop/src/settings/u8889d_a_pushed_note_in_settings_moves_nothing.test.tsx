import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { SettingValue } from "@contracts/extension_settings/SettingValue";
import type { Capability } from "@contracts/extension/Capability";
import { RpcError } from "../app/seam";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import { mountRail } from "../rail/railFixture";
import { copy } from "./copy";
import { createUpdates, UpdatesProvider } from "../state/updates";
import { createFakeApp } from "../testing/fakeApp";
import { AppSettings } from "./AppSettings";
import { ExtensionPage } from "./ExtensionPage";

afterEach(cleanup);

const declared = (name: string, label: string, type: SettingValue["type"], value: string | number | boolean, choices?: string[]): SettingValue => ({ name, label, type, default: value, value, choices: choices ?? null });

const SETTINGS = [
  declared("runsOn", "Runs on", "choice", "This Mac", ["This Mac", "GitHub CI"]),
  declared("atOnce", "Todos at once", "count", 2),
  declared("notes", "Notes to CI Agents", "bool", false),
  { ...declared("continueHere", "Continue on this Mac", "bool", false), when: { setting: "runsOn", equals: "GitHub CI" } },
];

const mount = async (waiting: Capability[] = []) => {
  const mounted = await mountRail([]);
  mounted.app.handlers["extension.settings"] = () => ({ dir: "hum", on: true, description: "Owns Todos.", waiting, settings: SETTINGS });
  mounted.app.handlers["extension.approve"] = () => null;
  mounted.app.handlers["extension.setSetting"] = () => null;
  mounted.app.handlers["extension.setOn"] = () => ({ waiting: [] });

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}><ExtensionPage connection={mounted.connected} dir="hum" name="hum" /></ConnectedProjectContext></ToastHost>);
  await screen.findByRole("combobox", { name: "Runs on" });

  return mounted.app;
};

/** What the page holds: the Toast region is not the page. */
const ownElements = () => [...document.querySelectorAll("*")].filter(element => !element.closest(".app-toasts"));

it("u8889d_a_pushed_note_in_settings_moves_nothing: an extension refusal is one toast", async () => {
  const app = await mount();
  const refusal = new RpcError(-32602, "acme/shop-web is public. hum runs its Todos on this Mac.");
  const before = ownElements().filter(element => !element.closest(".extension-row"));

  app.handlers["extension.setSetting"] = () => { throw refusal; };

  fireEvent.click(screen.getByRole("combobox", { name: "Runs on" }));

  fireEvent.click(await screen.findByRole("option", { name: "GitHub CI" }));

  await waitFor(() => expect([...document.querySelectorAll(".app-toasts")].map(each => each.textContent).join(" ")).toContain(refusal.message));
  expect(document.querySelectorAll(".extension-refusal, .mounted-line")).toHaveLength(0);
  expect(ownElements().filter(element => !element.closest(".extension-row")).length).toBe(before.length);
});

it("u8889d_a_pushed_note_in_settings_moves_nothing: a refusal toast is dismissed", async () => {
  const app = await mount();

  app.handlers["extension.setSetting"] = () => { throw new RpcError(-32602, "refused for now"); };

  fireEvent.click(screen.getByRole("combobox", { name: "Runs on" }));

  fireEvent.click(await screen.findByRole("option", { name: "GitHub CI" }));
  await screen.findByText("refused for now");

  const dismiss = screen.getByRole("button", { name: /dismiss/i });

  fireEvent.click(dismiss);
  await waitFor(() => expect(dismiss.isConnected).toBe(false));
});

it("u8889d_a_pushed_note_in_settings_moves_nothing: update progress is a mark", async () => {
  const app = createFakeApp();

  app.updateFacts = { roundup: { version: "0.4.0", ready: "0.5.0" }, core: { version: "0.1.21", ready: "0.1.22" } };
  render(() => <ToastHost><UpdatesProvider value={createUpdates(app)}><AppSettings app={app} project={() => "/p"} /></UpdatesProvider></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new CustomEvent("open-app-settings", { detail: "updates" }));
  const press = await screen.findByRole("button", { name: copy.updateRoundup });
  const outside = () => [...document.querySelectorAll("*")].filter(element => !element.closest(".app-toasts, .state-mark"));
  let finish!: () => void;

  app.updateGate = new Promise<void>(resolve => { finish = resolve; });
  fireEvent.click(press);
  await waitFor(() => expect(press.getAttribute("aria-busy")).toBe("true"));
  const before = outside().length;

  app.emitUpdateProgress({ downloaded: 12_000_000, total: 40_000_000, stage: "downloading" });
  const mark = await screen.findByLabelText(copy.updateDownloading(12_000_000, 40_000_000));

  expect(mark.textContent).toBe(mark.getAttribute("aria-label"));
  expect(document.querySelectorAll(".mounted-line")).toHaveLength(0);
  expect(outside().length).toBe(before);
  finish();
});
