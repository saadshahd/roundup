import { ToastHost } from "../testing/toastHost";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ProjectPage } from "../settings/ProjectPage";
import { notice } from "../testing/notices";
import { RpcError } from "../app/seam";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountRail, railCallsTo } from "./railFixture";

afterEach(cleanup);

const engines = [
  { id: "first", label: "Claude Code", models: [{ id: "m1", label: "Model one" }], efforts: [{ id: "e1", label: "Effort one" }] },
  { id: "second", label: "OpenCode", models: [{ id: "m2", label: "Model two" }], efforts: [] },
];

const roles = (door: { engine: string | null; model: string | null; effort: string | null }) => [
  { role: "door", ...door },
  { role: "subagent", engine: null, model: null, effort: null },
];

const mount = async (served = roles({ engine: null, model: null, effort: null }), offered = engines) => {
  const mounted = await mountRail([]);
  mounted.app.handlers["project.get"] = () => ({ worktrees: { on: false, check: null }, mcp: { on: true }, machine: null, models: { roles: served } });
  mounted.app.handlers["models.list"] = () => ({ engines: offered });
  mounted.app.handlers["project.setModels"] = () => null;
  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}><ProjectPage /></ConnectedProjectContext></ToastHost>);

  return mounted.app;
};

const pick = async (picker: string, option: string) => {
  fireEvent.click(await screen.findByRole("button", { name: new RegExp(picker) }));
  fireEvent.click(await within(await screen.findByRole("listbox", { name: picker })).findByRole("option", { name: option }));
};

it("u8336_a_models_group_holds_a_row_per_role_with_use_the_default_first", async () => {
  await mount();
  const group = await screen.findByRole("group", { name: "Models" });
  expect(within(group).getAllByRole("group").map(row => row.getAttribute("aria-label"))).toEqual(["Agent", "Subagent"]);
  fireEvent.click(await screen.findByRole("button", { name: /Agent Engine/ }));
  const options = within(await screen.findByRole("listbox", { name: "Agent Engine" })).getAllByRole("option");
  expect(options.map(option => option.textContent)).toEqual(["Use the default", "Claude Code", "OpenCode"]);
});

it("u8336_no_roles_shows_no_group", async () => {
  await mount([]);
  await screen.findByLabelText("Check before landing");
  expect(screen.queryAllByRole("combobox")).toHaveLength(0);
  expect(screen.queryAllByRole("button", { name: /Engine/ })).toHaveLength(0);
});

it("u8336_a_role_with_no_engine_offers_no_model_or_effort_and_the_pickers_cascade", async () => {
  const app = await mount();
  await screen.findByRole("button", { name: /Agent Engine/ });
  await pick("Agent Engine", "OpenCode");
  await waitFor(() => expect(railCallsTo(app, "project.setModels")).toHaveLength(1));
  fireEvent.click(await screen.findByRole("button", { name: /Agent Model/ }));
  expect(within(await screen.findByRole("listbox", { name: "Agent Model" })).getAllByRole("option").map(option => option.textContent)).toEqual(["Use the default", "Model two"]);
});

it("u8336_each_choice_commits_the_models_whole_in_order_and_an_engine_change_resets_the_rest", async () => {
  const app = await mount(roles({ engine: "first", model: "m1", effort: "e1" }));
  await pick("Agent Effort", "Use the default");
  await waitFor(() => expect(railCallsTo(app, "project.setModels")).toHaveLength(1));
  await pick("Agent Engine", "OpenCode");
  await waitFor(() => expect(railCallsTo(app, "project.setModels")).toHaveLength(2));
  expect(railCallsTo(app, "project.setModels")).toEqual([
    { roles: [{ role: "door", engine: "first", model: "m1", effort: null }, { role: "subagent", engine: null, model: null, effort: null }] },
    { roles: [{ role: "door", engine: "second", model: null, effort: null }, { role: "subagent", engine: null, model: null, effort: null }] },
  ]);
});

it("u8336_a_refused_commit_shows_as_the_pages_failures_do", async () => {
  const app = await mount();

  app.handlers["project.setModels"] = () => { throw new RpcError(-32602, "Model refused"); };

  await pick("Agent Engine", "OpenCode");

  await waitFor(() => notice("alert"));
});

it("rr8703b_project_settings_has_no_readback_row", async () => {
  await mount();
  const group = await screen.findByRole("group", { name: "Models" });
  expect(within(group).queryByRole("group", { name: /readback/i })).toBeNull();
  expect(screen.queryByRole("button", { name: /Readback/i })).toBeNull();
});

it("ar1_a_role_picks_the_automatic_engine_the_daemon_offers_and_it_saves_no_model_or_effort", async () => {
  const automatic = { id: "auto", label: "Automatic", models: [], efforts: [] };
  const app = await mount(roles({ engine: "first", model: "m1", effort: "e1" }), [...engines, automatic]);
  await screen.findByRole("button", { name: /Agent Model/ });
  await pick("Agent Engine", "Automatic");
  await waitFor(() => expect(railCallsTo(app, "project.setModels")).toHaveLength(1));
  expect(railCallsTo(app, "project.setModels")).toEqual([
    { roles: [{ role: "door", engine: "auto", model: null, effort: null }, { role: "subagent", engine: null, model: null, effort: null }] },
  ]);
});

it("ar1_a_role_on_automatic_shows_no_model_or_effort_picker", async () => {
  await mount(roles({ engine: "auto", model: null, effort: null }), [...engines, { id: "auto", label: "Automatic", models: [], efforts: [] }]);
  await screen.findByRole("button", { name: /Agent Engine/ });
  expect(screen.queryByRole("button", { name: /Agent Model/ })).toBeNull();
  expect(screen.queryByRole("button", { name: /Agent Effort/ })).toBeNull();
});

it("u11215c_a_picker_without_options_reads_pick_an_engine_first_and_is_disabled", async () => {
  await mount();

  for (const picker of ["Agent Model", "Agent Effort"]) expect(within(await screen.findByRole("button", { name: new RegExp(`${picker} Pick an engine first`) })).getByText("Pick an engine first").closest("button")?.hasAttribute("disabled")).toBe(true);

  await pick("Agent Engine", "OpenCode");
  expect((await screen.findByRole("button", { name: /Agent Model/ })).hasAttribute("disabled")).toBe(false);
  expect(screen.queryByRole("button", { name: /Agent Effort/ })).toBeNull();
});
