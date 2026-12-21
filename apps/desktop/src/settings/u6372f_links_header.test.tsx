import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AppSettings } from "./AppSettings";
import { copy } from "./copy";
import { appSettings } from "./preferences";
import { connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";

afterEach(() => { cleanup(); localStorage.clear(); });

it("u6372f_links_header_defaults_on_and_the_choice_rides_every_open_tab", async () => {
  const app = createFakeApp();
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Terminal" }));
  const panel = within(await screen.findByLabelText("Terminal", { selector: '[role="tabpanel"]' }));
  const row = await waitFor(() => panel.getByRole("switch", { name: "Links header" }));

  expect(appSettings().linksHeader).toBe(true);
  await waitFor(() => expect(app.calls.filter(call => call.method === "agent.linksHeader").map(call => call.params)).toEqual([{ on: true }]));

  fireEvent.click(row);
  await waitFor(() => expect(appSettings().linksHeader).toBe(false));
  expect(JSON.parse(localStorage.getItem("roundup:app-settings") ?? "null")).toEqual({ linksHeader: false });
  await waitFor(() => expect(app.calls.filter(call => call.method === "agent.linksHeader").map(call => call.params)).toEqual([{ on: true }, { on: false }]));
  connected.stopTerminalScheme();
});

it("u11215e_links_header_is_on_the_terminal_page_and_not_the_editor_page", async () => {
  render(() => <ToastHost><AppSettings app={createFakeApp()} project={() => "/p"} /></ToastHost>);
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Terminal" }));
  const terminal = within(await screen.findByLabelText("Terminal", { selector: '[role="tabpanel"]' }));

  const linksHeader = terminal.getByRole("switch", { name: "Links header" });
  fireEvent.click(linksHeader);
  await waitFor(() => expect(appSettings().linksHeader).toBe(false));
  fireEvent.click(screen.getByRole("tab", { name: "Editor" }));
  const editor = within(await screen.findByLabelText("Editor", { selector: '[role="tabpanel"]' }));

  editor.queryAllByRole("switch").forEach(each => fireEvent.click(each));
  await waitFor(() => expect(appSettings().linksHeader).toBe(false));
});

it("u11215g_the_font_family_default_names_fira_code", async () => {
  render(() => <ToastHost><AppSettings app={createFakeApp()} project={() => "/p"} /></ToastHost>);
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Terminal" }));
  const terminal = within(await screen.findByLabelText("Terminal", { selector: '[role="tabpanel"]' }));

  expect(appSettings().fontFamily).toBe("");
  expect(terminal.getByRole("combobox", { name: "Font family" }).textContent).toContain(copy.fontDefault);
});
