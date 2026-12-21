import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import type { NativeOpen, UpdateFacts } from "../app/seam";
import type { ConnectedProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { RequestedApp as App } from "../testing/requestedApp";
import { seedApp } from "../testing/seeds";
import { copy } from "../toasts/copy";
import { copy as sharedCopy } from "../sharedCopy";
import "../window/nativeOpen";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); vi.restoreAllMocks(); });

const KEY = "project-0000000000000000";

const READY: UpdateFacts = { roundup: { version: "0.4.0", ready: "0.5.0" }, core: { version: "0.1.21", ready: "0.1.22" } };

const mount = async () => {
  const app = seedApp("agents-10", Date.now()).app;
  let connected!: ConnectedProject;

  render(() => <App app={app} initialShelfOpen={false} reducedMotion={() => true} clock={Date.now} prepareIdle={each => { connected = each; }} />);
  await screen.findAllByRole("treeitem");

  return { app, connected: () => connected };
};

const comma = () => fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });

const beneath = () => [".window-bar .next-slot", "[data-layout-panel=rail]", ".settings-center-content"].map(selector => document.querySelector<HTMLElement>(selector)?.closest<HTMLElement>("[inert]") ?? null);

it("u11217a_settings_covers_the_whole_window_and_leaves_what_lies_beneath_unchanged", async () => {
  const { app, connected } = await mount();
  const other = connected().rail.nodes.filter(node => node.kind === "agent")[1];

  connected().rail.select(other?.id ?? null);
  flush();
  const selected = connected().rail.selected();
  const before = app.calls.length;

  expect(beneath().every(node => node === null)).toBe(true);
  comma();
  const view = await screen.findByRole("region", { name: "Settings" });

  expect(beneath().every(node => node !== null)).toBe(true);
  expect(connected().rail.selected()).toBe(selected);
  expect(app.calls.slice(before).map(call => call.method)).not.toContain("terminal.resize");
  fireEvent.keyDown(view, { key: "Escape", code: "Escape" });
  await waitFor(() => expect(document.querySelector(".settings-view")).toBeNull());
  expect(beneath().every(node => node === null)).toBe(true);
  expect(connected().rail.selected()).toBe(selected);
  expect(app.calls.slice(before).map(call => call.method)).not.toContain("terminal.resize");
});

it("u11217a_the_title_bar_still_drags_and_zooms_while_settings_is_open", async () => {
  const { app } = await mount();

  comma();
  await screen.findByRole("region", { name: "Settings" });
  const bar = document.querySelector<HTMLElement>(".window-bar") ?? document.body;
  const kinds = () => app.windowOperations.map(operation => operation.kind).filter(kind => kind === "drag" || kind === "zoom");

  expect(bar.closest("[inert]")).toBeNull();
  fireEvent.mouseDown(bar, { button: 0, detail: 1 });
  await waitFor(() => expect(kinds()).toEqual(["drag"]));
  fireEvent.mouseDown(bar, { button: 0, detail: 2 });
  await waitFor(() => expect(kinds()).toEqual(["drag", "zoom"]));
});

it("u11217a_every_entry_opens_the_covering_view", async () => {
  const { connected } = await mount();
  const selected = connected().rail.selected();

  const opened = async () => {
    const view = await screen.findByRole("region", { name: "Settings" });

    expect(beneath().every(node => node !== null)).toBe(true);
    expect(connected().rail.selected()).toBe(selected);

    fireEvent.keyDown(view, { key: "Escape", code: "Escape" });
    await waitFor(() => expect(document.querySelector(".settings-view")).toBeNull());
  };

  window.dispatchEvent(new Event("open-app-settings"));
  await opened();
  comma();
  await opened();
});

it("u11217a_a_settings_link_opens_the_covering_view", async () => {
  const app = createFakeApp();

  app.add("/project");
  app.handlers["rail.tree"] = () => [];
  app.handlers["terminal.list"] = () => [];

  const idle = () => {};

  let receive: (request: NativeOpen) => void = idle;

  app.onNativeOpen = listener => {
    receive = listener;

    return () => {};
  };

  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} />);
  await waitFor(() => expect(receive).not.toBe(idle));

  receive({ kind: "link", url: `roundup://settings/terminal?project=${KEY}#fontSize` });
  await screen.findByRole("region", { name: "Settings" });

  expect(beneath().every(node => node !== null)).toBe(true);
  await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText("Font size")));
});

it("u11217a_the_updates_notice_opens_the_covering_view", async () => {
  const app = createFakeApp();

  app.updateFacts = READY;
  render(() => <App app={app} reducedMotion={() => true} clock={Date.now} />);
  fireEvent.click(await screen.findByText(copy.updateName(sharedCopy.roundup, "0.5.0")));
  await screen.findByRole("region", { name: "Settings" });
  await screen.findByRole("tab", { name: "Updates", selected: true });
  expect(beneath().every(node => node !== null)).toBe(true);
});

it("u11217b_back_escape_and_cmd_comma_return_the_window_unchanged", async () => {
  const { connected } = await mount();
  const row = document.querySelector<HTMLElement>(".rail-row[data-id]");

  row?.focus();
  const selected = connected().rail.selected();

  for (const leave of [
    () => fireEvent.click(screen.getByRole("button", { name: "← Back" })),
    () => fireEvent.keyDown(screen.getByRole("region", { name: "Settings" }), { key: "Escape", code: "Escape" }),
  ]) {
    comma();
    await screen.findByRole("region", { name: "Settings" });
    leave();
    await waitFor(() => expect(document.querySelector(".settings-view")).toBeNull());
    expect(connected().rail.selected()).toBe(selected);
    expect(document.activeElement).toBe(row);
    expect(beneath().every(node => node === null)).toBe(true);
  }
});

it("u11217b_forward_reopens_settings", async () => {
  await mount();
  comma();
  await screen.findByRole("region", { name: "Settings" });
  fireEvent.keyDown(window, { key: "[", code: "BracketLeft", metaKey: true });
  await waitFor(() => expect(document.querySelector(".settings-view")).toBeNull());
  fireEvent.keyDown(window, { key: "]", code: "BracketRight", metaKey: true });
  await screen.findByRole("region", { name: "Settings" });
});

it("u11217c_a_menu_or_link_navigation_closes_settings", async () => {
  const { connected } = await mount();
  const other = connected().rail.nodes.filter(node => node.kind === "agent")[1];

  comma();
  await screen.findByRole("region", { name: "Settings" });
  connected().rail.select(other?.id ?? null);
  await waitFor(() => expect(document.querySelector(".settings-view")).toBeNull());
  expect(connected().rail.selected()).toBe(other?.id);
});

it("u11217c_a_project_switch_from_the_menu_closes_settings", async () => {
  const { connected } = await mount();

  comma();
  await screen.findByRole("region", { name: "Settings" });
  window.dispatchEvent(new CustomEvent("open-project-page", { detail: { path: connected().project.path, command: "import-work" } }));
  await waitFor(() => expect(document.querySelector(".settings-view")).toBeNull());
});
