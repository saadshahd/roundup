import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { AppSettings } from "./AppSettings";
import { copy } from "./copy";
import { appSettings, saveAppSettings } from "./preferences";
import { connectFakeProject } from "../terminal/paneHarness";
import { createScreens } from "../terminal/screens";
import { isOneEngineEnabled, lazyXtermEmulators } from "../terminal/lazyEmulator";
import { createFakeApp } from "../testing/fakeApp";
import { info, node } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";

afterEach(async () => {
  cleanup();
  vi.unstubAllGlobals();
  delete window.__ROUNDUP_ONE_ENGINE__;
  await saveAppSettings({ oneEngine: false });
  localStorage.clear();
});

const viewsOfANewPane = async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));

  const { app, connected } = await connectFakeProject([node("a")], [info("t-a")]);
  const screens = createRoot(() => createScreens(connected, lazyXtermEmulators()));

  screens.show("t-a", document.body.appendChild(document.createElement("div")));
  await vi.waitFor(() => expect(app.outputSubscriptions.length).toBeGreaterThan(0));

  const views = app.outputSubscriptions.map(({ view }) => view === true);

  screens.dispose();

  return views;
};

it.each([
  ["the stored flag", () => localStorage.setItem("roundup.oneEngine", "1")],
  ["the window flag", () => { window.__ROUNDUP_ONE_ENGINE__ = true; }],
  ["the App setting", () => saveAppSettings({ oneEngine: true })],
])("oe11_a_new_pane_uses_a_view_only_with_%s", async (_name, turnOn) => {
  expect(await viewsOfANewPane()).toEqual([false]);
  await turnOn();
  expect(await viewsOfANewPane()).toEqual([true]);
});

it("oe11_the_setting_starts_off_and_turning_it_off_clears_the_stored_flag", async () => {
  expect(appSettings().oneEngine).toBe(false);
  localStorage.setItem("roundup.oneEngine", "1");
  await saveAppSettings({ oneEngine: true });
  render(() => <ToastHost><AppSettings app={createFakeApp()} project={() => "/p"} /></ToastHost>);
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: copy.settingsTerminal }));

  const panel = within(await screen.findByLabelText(copy.settingsTerminal, { selector: '[role="tabpanel"]' }));

  fireEvent.click(await waitFor(() => panel.getByRole("switch", { name: copy.oneEngine })));
  await waitFor(() => expect(appSettings().oneEngine).toBe(false));
  expect(isOneEngineEnabled()).toBe(false);
});
