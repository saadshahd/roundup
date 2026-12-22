import { appSettings, saveAppSettings } from "./preferences";
import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AppSettings } from "./AppSettings";
import { createFakeApp } from "../testing/fakeApp";
import { RpcError } from "../app/seam";
import { ToastHost } from "../testing/toastHost";

afterEach(() => { cleanup(); localStorage.clear(); });

const open = async (project: string | null) => {
  const app = createFakeApp();

  // The App rejects a Project call with a blank path, as its routing does; naming is the App's own and needs none.
  app.handlers["shortcuts.export"] = () => { throw new RpcError(-32009, "Open a Project first"); };

  render(() => <ToastHost><AppSettings app={app} project={() => project} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByRole("tabpanel");

  return app;
};

it("a7505a_settings_agents_group_has_no_skill_switch", async () => {
  await open(null);
  expect(screen.queryByRole("switch", { name: /Claude Code/ })).toBeNull();
});

it("a7505c_settings_shows_no_error_without_a_project", async () => {
  const app = await open(null);
  fireEvent.click(await screen.findByRole("tab", { name: "Shortcuts" }));
  expect((await screen.findByRole("button", { name: "Save to file…" })).getAttribute("aria-disabled")).toBe("true");
  // The live-region announcer is always mounted and empty; an error is an alert with text.
  expect(screen.queryAllByRole("alert").filter(alert => alert.textContent?.trim())).toEqual([]);
  expect(app.calls.map(call => call.method)).not.toContain("shortcuts.export");
});

it("u11215d_engine_and_model_show_with_no_project", async () => {
  // U11246g: the Model picker shows only once an Engine is chosen.
  await saveAppSettings({ engine: "chosen-engine" });
  await open(null);

  expect(await screen.findByRole("button", { name: /^Engine/ })).toBeTruthy();
  expect(screen.getByRole("button", { name: /^Model/ })).toBeTruthy();
});

it("u11215d_the_permission_choice_reads_ask_for_each_tool_and_sends_the_same_mode", async () => {
  await open(null);
  fireEvent.click(await screen.findByRole("combobox", { name: "Permission mode" }));
  const options = await screen.findAllByRole("option");

  expect(options.map(option => option.textContent)).toEqual(["Claude Code default", "Ask for each tool", "Accept edits", "Plan", "Auto"]);
  const ask = options.find(option => option.textContent === "Ask for each tool");

  if (!ask) throw new Error("no Ask for each tool option");

  fireEvent.click(ask);
  await waitFor(() => expect(appSettings().permissionMode).toBe("default"));
});
