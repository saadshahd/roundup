import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { ExtensionRow } from "@contracts/extension_install/ExtensionRow";
import { NOT_FOUND_CODE, RpcError } from "../app/seam";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";
import { isChecked } from "../testing/checked";
import { mountRail, railCallsTo } from "../rail/railFixture";
import { Tabs } from "../ui/Tabs";
import { copy } from "./copy";
import { createExtensionRows } from "./AllExtensions";
import { ExtensionContents, ExtensionTabs } from "./ExtensionPage";

afterEach(cleanup);

const row = (dir: string, over: Partial<ExtensionRow> = {}): ExtensionRow => ({ dir, name: dir, source: "bundled", version: "0.1.0", on: false, chosen: true, appWide: false, ...over });

it("xm1b_the_settings_list_names_every_listed_extension_even_one_not_loaded", async () => {
  const mounted = await mountRail([]);
  let loaded = false;

  mounted.app.handlers["extension.list"] = () => [row("hum"), row("really", { on: true, appWide: true }), row("plain"), row("hum", { source: "installed", chosen: false })];
  mounted.app.handlers["extension.available"] = () => [];
  mounted.app.handlers["extension.settings"] = params => {
    // SAFETY: extension.settings is only ever called with the dir it reads.
    const { dir } = params as { dir: string };

    if (dir === "plain") return { dir, on: false, waiting: [], settings: [] };

    if (!loaded) throw new RpcError(NOT_FOUND_CODE, `Extension ${dir}`);

    return { dir, on: true, description: "Answers the stop judge.", waiting: [], settings: [] };
  };

  const Listed = () => {
    const extensions = createExtensionRows(() => mounted.connected);

    return <Tabs.Root lazyMount defaultValue="extensions:all"><Tabs.List><ExtensionTabs entries={extensions.entries()} project="moo" /></Tabs.List><ExtensionContents extensions={extensions} connection={mounted.connected} /></Tabs.Root>;
  };

  render(() => <ToastHost><ConnectedProjectContext value={mounted.connected}><Listed /></ConnectedProjectContext></ToastHost>);

  await screen.findByRole("tab", { name: "really" });
  expect(screen.getAllByRole("tab").map(tab => tab.textContent)).toEqual([copy.allExtensions, "really", "hum", "plain"]);
  expect(screen.getByText(copy.categoryAppExtensions(1))).toBeTruthy();
  expect(screen.getByText(copy.categoryProjectExtensions("moo", 2))).toBeTruthy();
  expect(railCallsTo(mounted.app, "extension.settings")).toEqual([]);

  fireEvent.click(screen.getByRole("tab", { name: "really" }));
  await screen.findByText(copy.extensionNotLoaded);

  fireEvent.click(screen.getByRole("tab", { name: "plain" }));
  expect(isChecked(await screen.findByRole("switch", { name: "plain" }))).toBe(false);
  expect(screen.getAllByRole("switch")).toHaveLength(1);

  loaded = true;
  fireEvent.click(screen.getByRole("tab", { name: "really" }));
  expect(isChecked(await screen.findByRole("switch", { name: "really" }))).toBe(true);
});
