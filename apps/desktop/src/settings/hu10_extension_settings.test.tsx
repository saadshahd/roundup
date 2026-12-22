import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { SettingValue } from "@contracts/extension_settings/SettingValue";
import type { Capability } from "@contracts/extension/Capability";
import type { LastAnswer } from "@contracts/extension_settings/LastAnswer";
import { RpcError } from "../app/seam";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import { isChecked } from "../testing/checked";
import { mountRail, railCallsTo } from "../rail/railFixture";
import { clockTime } from "../sharedCopy";
import { event } from "../testing/nodes";
import { copy } from "./copy";
import { ExtensionPage } from "./ExtensionPage";

afterEach(cleanup);

const declared = (name: string, label: string, type: SettingValue["type"], value: string | number | boolean, choices?: string[]): SettingValue => ({ name, label, type, default: value, value, choices: choices ?? null });

const SETTINGS = [
  declared("runsOn", "Runs on", "choice", "This Mac", ["This Mac", "GitHub CI"]),
  declared("atOnce", "Todos at once", "count", 2),
  declared("notes", "Notes to CI Agents", "bool", false),
  declared("branch", "Base branch", "text", "main"),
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

it("hu10_the_page_draws_declared_settings_and_switches", async () => {
  await mount();

  expect(isChecked(screen.getByRole("switch", { name: "hum" }))).toBe(true);
  expect(screen.getAllByRole("combobox")).toHaveLength(1);
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Todos at once" }).value).toBe("2");
  expect(screen.getAllByRole("switch").map(isChecked)).toEqual([true, false]);
  expect(document.querySelectorAll(".extension-description")).toHaveLength(1);
});

it("hu10_a_public_repo_refuses_github_ci_with_its_reason", async () => {
  const app = await mount();
  const refusal = new RpcError(-32602, "acme/shop-web is public. hum runs its Todos on this Mac.");

  app.handlers["extension.setSetting"] = () => { throw refusal; };

  fireEvent.click(screen.getByRole("combobox", { name: "Runs on" }));
  fireEvent.click(await screen.findByRole("option", { name: "GitHub CI" }));

  await waitFor(() => expect(screen.getAllByRole("status").map(each => each.textContent)).toContain(refusal.message));
});

it("hu10_changing_a_value_writes_the_setting", async () => {
  const app = await mount();
  const field = screen.getByRole("textbox", { name: "Todos at once" });

  fireEvent.input(field, { target: { value: "4" } });
  fireEvent.keyDown(field, { key: "Enter" });
  fireEvent.click(screen.getByRole("switch", { name: "Notes to CI Agents" }));

  await waitFor(() => expect(railCallsTo(app, "extension.setSetting")).toEqual([{ dir: "hum", name: "atOnce", value: 4 }, { dir: "hum", name: "notes", value: true }]));

  fireEvent.input(field, { target: { value: "0" } });
  fireEvent.keyDown(field, { key: "Enter" });

  expect(railCallsTo(app, "extension.setSetting")).toHaveLength(2);
});

it("hu10_a_row_with_a_when_hides_until_the_other_setting_has_that_value", async () => {
  await mount();

  expect(screen.getAllByRole("switch")).toHaveLength(2);
});

it("hu10_an_added_capability_is_named_on_the_switch_row_and_approved_there", async () => {
  const app = await mount(["ci"]);

  expect(await screen.findByText(line => line.includes(copy.addedList(["ci"])))).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Allow" }));

  await waitFor(() => expect(railCallsTo(app, "extension.approve")).toEqual([{ dir: "hum", name: "hum", uses: ["ci"] }]));
});

it("u11215g_extension_text_and_number_settings_show_their_hint", async () => {
  await mount();

  const field = screen.getByRole("textbox", { name: "Todos at once" });

  expect(field.parentElement?.querySelector(".settings-hint")?.textContent).toBe(copy.numberHint);
  expect(screen.getByRole("textbox", { name: "Base branch" }).parentElement?.querySelector(".settings-hint")?.textContent).toBe(copy.textHint);
});

const lineFor = async (last: LastAnswer) => {
  const app = await mount();
  app.handlers["extension.settings"] = () => ({ dir: "hum", on: true, description: "Owns Todos.", waiting: [], settings: SETTINGS, last_answer: last });
  app.emit(event({ name: "extension.answered" }));

  return (await screen.findByText(copy.lastAnswer(last))).textContent;
};

const at = Date.now();

const ANSWERED: LastAnswer = { state: "answered", at, point: "Stop judge", verdict: "asks", ms: 240 };

const FAILED: LastAnswer = { state: "failed", at, point: "Stop judge", cause: "Needs a key: save one in Settings" };

it("xm24_a_decided_answer_shows_time_point_verdict_and_latency", async () => {
  expect(await lineFor(ANSWERED)).toBe(`Last answer ${clockTime.format(at)} · Stop judge · the Agent asks you something · 0.2 s`);
});

it("xm24_a_newer_error_shows_its_cause_in_place_of_the_answer", async () => {
  expect(await lineFor(FAILED)).toBe(`Last error ${clockTime.format(at)} · Stop judge · Needs a key: save one in Settings`);
});

it("xm24_no_answer_yet_shows_the_empty_line", async () => {
  expect(await lineFor({ state: "unasked" })).not.toMatch(/\d/);
});

it("xm24_the_line_holds_no_input_text_key_or_cost", async () => {
  expect(Object.keys(ANSWERED).sort()).toEqual(["at", "ms", "point", "state", "verdict"]);
  expect(await lineFor(ANSWERED)).not.toMatch(/[$€£]|cost|price|token/i);
});
