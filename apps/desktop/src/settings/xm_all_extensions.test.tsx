import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { ExtensionRow } from "@contracts/extension_install/ExtensionRow";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import { mountRail, railCallsTo, settled } from "../rail/railFixture";
import { copy } from "./copy";
import { AllExtensions, createExtensionRows } from "./AllExtensions";

afterEach(cleanup);

const row = (over: Partial<ExtensionRow>): ExtensionRow => ({ dir: "really", name: "really", source: "bundled", version: "0.1.0", on: false, chosen: true, appWide: false, ...over });

const addButton = (index: number) => {
  const found = screen.getAllByRole("button", { name: copy.addExtension })[index];

  if (!found) throw new Error("no Add button");

  return found;
};

const mount = async (rows: ExtensionRow[]) => {
  const [first = row({})] = rows;
  const mounted = await mountRail([]);

  mounted.app.handlers["extension.list"] = () => rows;
  mounted.app.handlers["extension.available"] = () => [{ name: "example", source: "example-extension", version: "0.2.0" }];
  mounted.app.handlers["extension.stage"] = () => ({ id: "s1", name: "example", source: "example-extension", version: "0.2.0", uses: ["decide"], added: ["decide"] });
  mounted.app.handlers["extension.install"] = () => first;
  mounted.app.handlers["extension.update"] = () => first;
  mounted.app.handlers["extension.remove"] = () => null;

  const Listed = () => <AllExtensions connection={mounted.connected} extensions={createExtensionRows(() => mounted.connected)} />;

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}><Listed /></ConnectedProjectContext></ToastHost>);
  await screen.findByText(first.name);

  const answer = async (accepted: boolean) => {
    await waitFor(() => expect(mounted.app.questions).toHaveLength(1));
    mounted.app.answerQuestion?.(accepted);

    const [question] = mounted.app.questions;

    if (!question) throw new Error("no alert asked");

    return question;
  };

  return { app: mounted.app, answer };
};

it("xm1_the_all_extensions_tab_lists_each_bundled_and_installed_extension", async () => {
  await mount([row({ value: "97.5% coverage" }), row({ dir: "mine", name: "mine", source: "installed", on: true, version: "1.0.0" })]);

  expect(screen.getAllByRole("button", { name: copy.removeExtension })).toHaveLength(1);
  expect(screen.getAllByRole("button", { name: copy.updateExtension })).toHaveLength(1);
  expect(screen.getByRole("button", { name: copy.resetExtension })).toBeTruthy();
  expect(screen.getByRole("button", { name: copy.removeExtension })).toBeTruthy();
});

it("xm5_add_installs_the_folder_and_approves_nothing", async () => {
  const { app, answer } = await mount([row({})]);

  fireEvent.click(addButton(0));
  fireEvent.input(await screen.findByRole("textbox", { name: copy.addSource }), { target: { value: "example-extension" } });
  fireEvent.click(addButton(0));

  const asked = await answer(true);

  await waitFor(() => expect(railCallsTo(app, "extension.install")).toEqual([{ id: "s1" }]));
  expect(asked.message).toContain("example-extension");
  expect(asked.message).toContain("0.2.0");
  expect(railCallsTo(app, "extension.stage")).toEqual([{ source: "example-extension" }]);
  expect(railCallsTo(app, "extension.approve")).toEqual([]);
});

it("xm5_a_cancelled_alert_installs_nothing", async () => {
  const { app, answer } = await mount([row({})]);

  fireEvent.click(addButton(1));

  await answer(false);
  await settled();
  expect(railCallsTo(app, "extension.install")).toEqual([]);
});

it("xm8_an_update_alert_lists_only_the_added_capabilities", async () => {
  const { app, answer } = await mount([row({ dir: "mine", name: "mine", source: "installed" })]);

  fireEvent.click(screen.getByRole("button", { name: copy.updateExtension }));

  const asked = await answer(true);

  await waitFor(() => expect(railCallsTo(app, "extension.update")).toEqual([{ id: "s1" }]));
  expect(railCallsTo(app, "extension.stage")).toEqual([{ dir: "mine" }]);
  expect(asked.message).toContain(copy.addedList(["decide"]));
});

it("xm10_reset_a_bundled_extension_leaves_it_listed_and_off", async () => {
  const { app, answer } = await mount([row({})]);

  fireEvent.click(screen.getByRole("button", { name: copy.resetExtension }));

  const asked = await answer(true);

  await waitFor(() => expect(railCallsTo(app, "extension.remove")).toEqual([{ dir: "really" }]));
  expect(asked.title).toBe(copy.resetTitle("really"));
});

it("xm27_an_installed_extension_row_holds_a_switch_that_calls_set_on", async () => {
  const { app } = await mount([row({ dir: "needs-me", name: "needs-me", source: "installed", on: false }), row({ on: true })]);
  const calls: unknown[] = [];

  app.handlers["extension.setOn"] = params => { calls.push(params);

 return { waiting: [] }; };

  const off = screen.getByRole("switch", { name: "needs-me" });
  const bundled = screen.getByRole("switch", { name: "really" });

  expect(off.getAttribute("aria-checked")).toBe("false");
  expect(bundled.getAttribute("aria-checked")).toBe("true");
  expect(screen.queryByText(/Turned off/)).toBeNull();

  fireEvent.click(off);
  await waitFor(() => expect(calls).toEqual([{ dir: "needs-me", on: true }]));
});

it("xm27_a_failed_set_on_leaves_the_switch_and_shows_the_error", async () => {
  const { app } = await mount([row({ dir: "needs-me", name: "needs-me", source: "installed", on: false })]);

  app.handlers["extension.setOn"] = () => { throw new Error("needs-me cannot turn on"); };

  fireEvent.click(screen.getByRole("switch", { name: "needs-me" }));

  await screen.findByText(/needs-me cannot turn on/);
  expect(screen.getByRole("switch", { name: "needs-me" }).getAttribute("aria-checked")).toBe("false");
});
