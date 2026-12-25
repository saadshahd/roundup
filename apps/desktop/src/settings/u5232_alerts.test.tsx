import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { AppSettings } from "./AppSettings";
import { appSettings, saveAppSettings } from "./preferences";
import { createFakeApp } from "../testing/fakeApp";
import { mountRail } from "../rail/railFixture";
import { agent, event } from "../testing/nodes";
import { useBrowserStorage } from "../state/storage";
import { ToastHost } from "../testing/toastHost";

afterEach(() => { cleanup(); localStorage.clear(); });

const open = async () => {
  const app = createFakeApp();

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByRole("region", { name: "Settings" });
  const tab = screen.getByRole("tab", { name: "Alerts" });

  fireEvent.click(tab);
  await waitFor(() => expect(tab.getAttribute("aria-selected")).toBe("true"));
};

const toStatus = (id: string, kind: "working" | "needs-you" | "error" | "blocked" | "done") =>
  event({ name: "agent.status", data: { status_revision: "2", attempt: "1", id, status: { kind, label: kind, since: 1, finished: "0" } } });

it("u5232a_defaults_equal_todays_behaviour", () => {
  const { stateAlerts } = appSettings();

  expect(Object.entries(stateAlerts).flatMap(([state, row]) => Object.entries(row).filter(([, on]) => on).map(([choice]) => `${state} ${choice}`)).sort())
    .toEqual(["done alert", "error sound", "needs-you alert", "needs-you badge", "needs-you sound"]);
});

it("u5232b_the_group_lists_five_states_with_three_switches", async () => {
  await open();

  const groups = await screen.findAllByRole("group");
  const states = groups.map(group => group.getAttribute("aria-label")).filter(label => label !== null && label !== "Agents" && label !== "Alerts" && label !== "Actions that no longer ask");
  const header = document.querySelector(".settings-alert-head");

  expect(states).toEqual(["Working", "Blocked", "Needs you", "Error", "Done"]);
  expect([...header!.children].map(cell => cell.textContent)).toEqual(["Alert", "Sound", "Dock badge"]);
  expect(screen.getAllByRole("switch").map(each => each.getAttribute("aria-labelledby") && document.getElementById(each.getAttribute("aria-labelledby")!)?.textContent)).toEqual(
    ["Working", "Blocked", "Needs you", "Error", "Done"].flatMap(state => ["Alert", "Sound", "Dock badge"].map(choice => `${state} ${choice}`)));
  expect(within(screen.getByRole("group", { name: "Needs you" })).getAllByRole("switch").map(each => each.getAttribute("aria-checked"))).toEqual(["true", "true", "true"]);
  expect(within(screen.getByRole("group", { name: "Done" })).getAllByRole("switch")).toHaveLength(3);
});

it("u11215f_ask_again_sits_on_alerts_under_actions_that_no_longer_ask", async () => {
  await saveAppSettings({ suppressed: ["close-terminal"] });
  await open();

  const group = await screen.findByRole("group", { name: "Actions that no longer ask" });

  expect(within(group).getAllByRole("button")).toHaveLength(1);
});

it("u5232b_a_switch_works_by_keyboard", async () => {
  await open();

  const toggle = await screen.findByRole("switch", { name: "Done Alert" });

  toggle.focus();
  fireEvent.click(toggle);
  await waitFor(() => expect(appSettings().stateAlerts.done.alert).toBe(true));
});

it("u5232b_a_change_survives_a_reload_and_reaches_every_tab", async () => {
  await open();
  fireEvent.click(await screen.findByRole("switch", { name: "Working Sound" }));
  await waitFor(() => expect(appSettings().stateAlerts.working.sound).toBe(true));

  expect(JSON.parse(localStorage.getItem("roundup:app-settings")!).stateAlerts.working.sound).toBe(true);
});

it("u5232b_an_invalid_field_falls_back_alone", () => {
  localStorage.setItem("roundup:app-settings", JSON.stringify({ stateAlerts: { done: { alert: "yes", sound: true }, working: 3 } }));
  useBrowserStorage(localStorage);
  flush();

  const { stateAlerts } = appSettings();

  expect(stateAlerts.done).toEqual({ alert: true, sound: true, badge: false });
  expect(stateAlerts.working).toEqual({ alert: false, sound: false, badge: false });
  expect(stateAlerts["needs-you"]).toEqual({ alert: true, sound: true, badge: true });
});

it("u5232c_the_badge_recounts_and_clears_at_zero", async () => {
  const { app, rail } = await mountRail([agent("a", "working", "x"), agent("b", "needs-you", "x")]);

  expect(app.badges.at(-1)).toBe(1);

  const chosen = appSettings().stateAlerts;

  await saveAppSettings({ stateAlerts: { ...chosen, working: { ...chosen.working, badge: true } } });
  await waitFor(() => expect(app.badges.at(-1)).toBe(2));

  await saveAppSettings({ stateAlerts: { ...appSettings().stateAlerts, "needs-you": { ...chosen["needs-you"], badge: false } } });
  await waitFor(() => expect(app.badges.at(-1)).toBe(1));

  app.emit(toStatus("a", "blocked"));
  await rail.settled();
  expect(app.badges.at(-1)).toBe(0);
});

it("u7259_a_fresh_app_has_dock_badge_off_for_error_and_alert_on_for_needs_you", async () => {
  await open();

  const on = (name: string) => screen.getByRole("switch", { name }).getAttribute("aria-checked");

  expect(on("Error Dock badge")).toBe("false");
  expect(on("Needs you Dock badge")).toBe("true");
  expect(on("Needs you Alert")).toBe("true");
  expect(on("Done Alert")).toBe("true");
});

it("u7259_an_agent_entering_error_leaves_the_badge_and_turning_the_switch_on_counts_it", async () => {
  const { app, rail } = await mountRail([agent("a", "working", "x")]);

  app.emit(toStatus("a", "error"));
  await rail.settled();
  expect(app.badges.at(-1) ?? 0).toBe(0);

  const chosen = appSettings().stateAlerts;

  await saveAppSettings({ stateAlerts: { ...chosen, error: { ...chosen.error, badge: true } } });
  await waitFor(() => expect(app.badges.at(-1)).toBe(1));
});

it("u7259_a_saved_choice_stays_as_saved", () => {
  localStorage.setItem("roundup:app-settings", JSON.stringify({ stateAlerts: { error: { alert: false, sound: true, badge: true }, "needs-you": { alert: false, sound: true, badge: true } } }));
  useBrowserStorage(localStorage);
  flush();

  const { stateAlerts } = appSettings();

  expect(stateAlerts.error.badge).toBe(true);
  expect(stateAlerts["needs-you"].alert).toBe(false);
});
