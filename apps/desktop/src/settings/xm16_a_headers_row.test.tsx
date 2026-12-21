import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import { mountRail, railCallsTo } from "../rail/railFixture";
import { copy } from "./copy";
import { ExtensionPage } from "./ExtensionPage";
import type { Capability } from "@contracts/extension/Capability";
import type { SettingValue } from "@contracts/extension_settings/SettingValue";

afterEach(cleanup);

const page = async (settings: () => SettingValue[], waiting: Capability[] = [], handlers: Record<string, (params: { header: string; value: string }) => null> = {}) => {
  const mounted = await mountRail([]);

  mounted.app.handlers["extension.settings"] = () => ({ dir: "really", on: true, description: null, waiting, settings: settings() });
  Object.assign(mounted.app.handlers, handlers);
  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}><ExtensionPage connection={mounted.connected} dir="really" name="really" /></ConnectedProjectContext></ToastHost>);

  return mounted;
};

it("xm16_a_header_value_reads_back_only_as_set", async () => {
  let names = ["X-Org"];

  const save = (params: { header: string; value: string }) => {
    names = params.value === "" ? names.filter(name => name !== params.header) : [...names, params.header];

    return null;
  };

  const mounted = await page(() => [{ name: "headers", label: "Gateway headers", type: "headers", default: {}, value: Object.fromEntries(names.map(name => [name, "set"])), choices: null }], [], { "extension.setSecret": save });

  const value = await screen.findByLabelText<HTMLInputElement>(copy.headerValue);

  expect(value.type).toBe("password");
  fireEvent.input(screen.getByLabelText(copy.headerName), { target: { value: "X-Team" } });
  fireEvent.input(value, { target: { value: "team-hunter2" } });
  fireEvent.click(screen.getByRole("button", { name: copy.secretSave }));
  await waitFor(() => expect(screen.getByRole("button", { name: copy.removeNamed("X-Team") })).toBeTruthy());
  expect(screen.queryByText(/team-hunter2/)).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: copy.removeNamed("X-Org") }));
  await waitFor(() => expect(railCallsTo(mounted.app, "extension.setSecret")).toEqual([
    { dir: "really", name: "headers", value: "team-hunter2", header: "X-Team" },
    { dir: "really", name: "headers", value: "", header: "X-Org" },
  ]));
});

it("xm15_a_command_row_says_it_waits_for_allow", async () => {
  await page(() => [{ name: "tokenCommand", label: "Token command", type: "command", default: "", value: "gateway-login", choices: null }], ["run"]);

  expect((await screen.findByLabelText<HTMLInputElement>("Token command")).value).toBe("gateway-login");
  expect(screen.getByText(copy.commandWaits)).toBeTruthy();
});
