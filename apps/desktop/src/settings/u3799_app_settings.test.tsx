import { showEverythingInApp } from "../testing/showEverything";
import { mkdirSync, writeFileSync } from "node:fs";
import { fakeEmulators } from "../terminal/paneHarness";
import { join } from "node:path";
import { captureDir } from "../testing/captures";
import { openLane } from "../todos/laneBrowser";
import { openProjectPage } from "../testing/menuProbe";
import { openTabs, tab, path } from "../header/stripFixture";
import { rowOf } from "../rail/railFixture";
import { workstream } from "../testing/nodes";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { createFakeApp } from "../testing/fakeApp";

afterEach(() => { cleanup(); localStorage.clear(); });

it("u3799_the_event_and_cmd_comma_open_app_settings_with_four_groups", async () => {
  render(() => <App app={createFakeApp()} reducedMotion={() => true} clock={Date.now} />);
  await screen.findByRole("button", { name: /Choose/ });
  fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });
  const view = await screen.findByRole("region", { name: "Settings" });
  expect(within(view).getAllByRole("tab").map(item => item.textContent)).toEqual(["Agents", "Engines", "Alerts", "Appearance", "Terminal", "Editor", "Pads", "Shortcuts", "Machines", "Phone", "Sharing", "All extensions", "Updates"]);
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });
  expect(screen.getByRole("region", { name: "Settings" })).toBe(view);
});

it("u3800_close_returns_the_center_and_focus", async () => {
  render(() => <App app={createFakeApp()} reducedMotion={() => true} clock={Date.now} />);
  const opener = await screen.findByRole("button", { name: /Choose/ });
  opener.focus();
  window.dispatchEvent(new Event("open-app-settings"));
  const view = await screen.findByRole("region", { name: "Settings" });
  fireEvent.keyDown(view, { key: "Escape", code: "Escape" });
  flush();
  expect(view.isConnected).toBe(false);
  expect(document.activeElement).toBe(opener);
  expect(screen.getByRole("button", { name: /Choose/ })).toBe(opener);
  fireEvent.keyDown(opener, { key: ",", code: "Comma", metaKey: true });
  await screen.findByRole("region", { name: "Settings" });
  fireEvent.click(within(screen.getByRole("region", { name: "Settings" })).getByRole("button", { name: "← Back" }));
  flush();
  expect(document.activeElement).toBe(opener);
});

it.each([["KeyY", "y", "⌃⇧Y"], ["Numpad1", "1", "⌃⇧1"], ["F13", "F13", "⌃⇧F13"]])("u3804_a_new_chord_opens_the_field_and_help_lists_it_%s", async (code, key, label) => {
  const { seedApp } = await import("../testing/seeds");
  const { HELP_ROWS } = await import("../keys/chords");
  const { copy } = await import("./copy");
  const controls = seedApp("agents-10", Date.now());
  render(() => <App app={controls.app} initialShelfOpen={false} reducedMotion={() => true} clock={Date.now} />);
  await screen.findAllByRole("treeitem");
  window.dispatchEvent(new Event("open-app-settings"));
  const settings = within(await screen.findByRole("region", { name: "Settings" }));
  fireEvent.click(settings.getByRole("tab", { name: "Shortcuts" }));
  const recorder = await settings.findByRole("button", { name: /^Quick add Todo/ });
  fireEvent.click(recorder);
  flush();
  expect(recorder.getAttribute("aria-pressed")).toBe("true");
  fireEvent.keyDown(window, { key, code, ctrlKey: true, shiftKey: true });
  await waitFor(() => expect(recorder.getAttribute("aria-pressed")).toBe("false"));
  fireEvent.click(within(screen.getByRole("region", { name: "Settings" })).getByRole("button", { name: "← Back" }));
  fireEvent.keyDown(window, { key: "T", code: "KeyT", metaKey: true, altKey: true });
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.keyDown(window, { key, code, ctrlKey: true, shiftKey: true });
  expect(await screen.findByRole("dialog")).toBeTruthy();
  expect(HELP_ROWS.findLast(row => row.what === copy.captureATodo)?.keys).toBe(label);
});


it("u3813_overview_has_no_sublinks_and_project_commands_open_selected_pages", async () => {
  const { app } = await openTabs({ api: [], web: [] });

  for (const name of ["api", "web"]) {
    app.of(path(name)).handlers["project.get"] = () => ({ worktrees: { on: false, check: null }, mcp: { on: true }, machine: null, models: { roles: [] } });
    app.of(path(name)).handlers["project.importDiscover"] = () => ({ candidates: [{ source: name, revision: "r", title: name, cwd: "", last_activity_ms: 1n }], excluded: [] });
    fireEvent.click(tab(name));
    await waitFor(() => expect(tab(name).getAttribute("aria-selected")).toBe("true"));

    openProjectPage("import-work");
    const page = await screen.findByRole("region", { name: "Import Claude Code" });
    expect(within(screen.getByRole("region", { name: "Centre" })).getByRole("region", { name: "Import Claude Code" })).toBe(page);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await within(page).findByRole("checkbox", { name: new RegExp(name) })).toBeTruthy();
    fireEvent.click(within(page).getByRole("button", { name: "Close" }));

    expect(app.of(path(name)).calls.filter(call => call.method === "project.importDiscover")).toHaveLength(1);
  }
});


it("u3814_project_switch_keeps_each_page_with_its_project", async () => {
  const { app } = await openTabs({ api: [], web: [] });

  for (const name of ["api", "web"]) {
    app.of(path(name)).handlers["project.get"] = () => ({ worktrees: { on: false, check: null }, mcp: { on: true }, machine: null, models: { roles: [] } });
    app.of(path(name)).handlers["project.importDiscover"] = () => ({ candidates: [{ source: name, revision: "r", title: name, cwd: "", last_activity_ms: 1n }], excluded: [] });
  }

  const heading = "Import Claude Code";

  for (const name of ["api", "web"]) {
    fireEvent.click(tab(name));
    await waitFor(() => expect(tab(name).getAttribute("aria-selected")).toBe("true"));
    openProjectPage("import-work");
    const page = await screen.findByRole("region", { name: heading });

    fireEvent.click(await within(page).findByRole("checkbox", { name: new RegExp(name) }));
    fireEvent.click(within(page).getByRole("button", { name: name === "api" ? "Last month" : "Last day" }));
  }

  fireEvent.click(tab("api"));
  await waitFor(() => expect(tab("api").getAttribute("aria-selected")).toBe("true"));
  const page = await screen.findByRole("region", { name: heading });

  expect(await within(page).findByRole("checkbox", { name: /api/ })).toBeTruthy();
  expect(within(page).getByRole("button", { name: "Last month" }).getAttribute("aria-pressed")).toBe("true");
  expect(within(page).queryByRole("checkbox", { name: /web/ })).toBeNull();
  expect(app.of(path("api")).calls.filter(call => call.method === "project.importCommit")).toHaveLength(0);
});

it("u3814_escape_restores_the_previous_center_and_focus_missing_element", async () => {
  await openTabs({ api: [workstream("w")] });
  const opener = document.createElement("button");
  document.body.append(opener);
  opener.focus();
  openProjectPage("import-work");
  const page = await screen.findByRole("region", { name: "Import Claude Code" });
  opener.remove();
  fireEvent.keyDown(page, { key: "Escape", code: "Escape" });
  await waitFor(() => expect(document.activeElement?.closest(".rail")).not.toBeNull());
});


it("u3814_switching_settings_pages_keeps_the_original_return_destination", async () => {
  await openTabs({ api: [workstream("w")] });
  const overview = document.querySelector<HTMLElement>(".rail-actions button")!;
  overview.focus();
  window.dispatchEvent(new Event("open-app-settings"));
  const appPage = await screen.findByRole("region", { name: "Settings" });
  openProjectPage("import-work");
  const imported = await screen.findByRole("region", { name: "Import Claude Code" });
  expect(appPage.isConnected).toBe(false);
  fireEvent.keyDown(imported, { key: "Escape", code: "Escape" });
  await waitFor(() => expect(document.activeElement).toBe(overview));
  expect(imported.isConnected).toBe(false);
});

it.skipIf(!captureDir("U3813"))("u3813_u3814_u3815_rendered_project_pages", async () => {
  const lane = await openLane(1512, "dark", "builder-3511");

  try {
    await lane.capture("U3813", "tree-40-overview");
    await lane.browser("record", "start", join(captureDir("U3814")!, "project-pages.webm"));
    await lane.until("!!window.__fake && !!window.__select");
    await lane.evaluate(`(() => {
      window.__fake.app.handlers['project.importDiscover'] = () => ({ candidates: Array.from({ length: 10 }, (_, at) => ({ source: 's' + at, revision: 'r' + at, title: ('長い会話 🪁 ' + at + ' ').repeat(12), cwd: 'src', last_activity_ms: 1n })), excluded: [] });
      window.dispatchEvent(new CustomEvent('open-project-page', { detail: { path: '/Users/you/harness', command: 'import-work' } }));
      return true;
    })()`);
    await lane.until("document.querySelectorAll('.import-check').length === 10");
    await lane.capture("U3814", "import-page");
    await lane.browser("click", ".import-check");
    await lane.evaluate(`(() => {
      window.__fake.app.handlers['project.importCommit'] = () => ({ outcomes: [{ source: 's0', workstream: null, agent: null, error: { code: -32003, message: 'Import could not copy this conversation because storage is unavailable. Free disk space, then retry Import.', outcome: 'failed' } }] });
      return true;
    })()`);
    await lane.browser("click", ".import-confirm");
    await lane.until("document.querySelector('.import-candidate [role=alert]')?.checkVisibility()");
    await lane.capture("U3815", "partial-failure");
    await lane.evaluate(`(() => {
      const write = Storage.prototype.setItem;
      Storage.prototype.setItem = function(key, value) { if (key.startsWith('roundup:import:')) throw new Error('Storage is full'); return write.call(this, key, value); };
      document.querySelectorAll('.import-check')[1].click();
      return true;
    })()`);
    await lane.until("document.querySelector('.import-panel').textContent.includes('could not be saved for reload')");
    await lane.capture("U3815", "retention-failure");
    await lane.evaluate(`(() => { window.dispatchEvent(new CustomEvent('open-project-page', { detail: { path: '/Users/you/harness', command: 'import-work' } })); return true; })()`);
    await lane.until("!!document.querySelector('.settings-view')");
    await lane.browser("click", '.rail-row[data-id="agent-1"]');
    expect(await lane.evaluate("!!document.querySelector('.settings-view')")).toBe(true);
    await lane.browser("click", "#shelf-tab-pads");
    expect(await lane.evaluate("!!document.querySelector('.settings-view')")).toBe(true);
    await lane.browser("click", ".terminal-new");
    await lane.until("!!document.querySelector('.bubble:not([hidden])')");
    expect(await lane.evaluate("!!document.querySelector('.settings-view')")).toBe(true);
    await lane.capture("U3814", "terminal-bubble-and-settings");
    await lane.browser("click", ".bubble [aria-label=Minimise]");
    await lane.browser("click", ".settings-head button");
    await lane.until("!document.querySelector('.settings-view')");
    mkdirSync(join(captureDir("U3814")!, "base"), { recursive: true });
    writeFileSync(join(captureDir("U3814")!, "base", "pads.checks.json"), JSON.stringify(await lane.evaluate("window.__checks()")) + "\n");
    const origin = await lane.evaluate<string>("location.origin");

    for (const seed of ["agents-10", "tree-40", "first-run"]) {
      await lane.evaluate("localStorage.clear()");
      await lane.browser("open", `${origin}/harness.html?view=workstreams&items=1&tabs=1&seed=${seed}`);
      await lane.until("!!document.querySelector('.window')");

      if (seed !== "first-run") {
        await lane.until("!!window.__select");
        await lane.capture("U3813", `${seed}-overview`);
        await lane.evaluate("window.dispatchEvent(new CustomEvent('open-project-page', { detail: { path: document.querySelector('.project-tab[data-selected=true]').dataset.path, command: 'import-work' } }))");
        await lane.until("!!document.querySelector('.import-panel')");
        await lane.capture("U3814", `${seed}-import`);

        if (seed === "tree-40") {
          await lane.evaluate("(() => { window.__fake.app.chooser.path = '/Users/you/second-project'; return true; })()");
          await lane.browser("click", ".strip-add");
          await lane.until("document.querySelector('.project-tab[data-selected=true]')?.dataset.path === '/Users/you/second-project'");
          await lane.until("!document.querySelector('.import-panel')");
          await lane.browser("click", '.project-tab[data-path="/Users/you/harness"] .tab-name');
          await lane.until("!!document.querySelector('.import-panel')");
          await lane.capture("U3814", "original-project-import");
        }
      } else {
        await lane.until("!!document.querySelector('.empty') || !!document.querySelector('.choose-project') || document.body.textContent.includes('Choose')");
        await lane.capture("U3813", "first-run");
      }
    }

    expect(await lane.evaluate("document.querySelectorAll('.rail-import').length")).toBe(0);
  } finally {
    try { await lane.browser("record", "stop"); } finally { await lane.close(); }
  }
}, 60_000);

it.each([false, true])("u4277a_sections_work_by_pointer_and_keyboard_project_%s", async project => {
  const { seedApp } = await import("../testing/seeds");
  const app = project ? seedApp("empty-project", Date.now()).app : createFakeApp();
  app.handlers["extension.list"] = () => [];
  render(() => <App app={app} reducedMotion={() => true} clock={Date.now} createEmulator={fakeEmulators().factory} />);

  if (project) await screen.findByRole("tree", { name: "Rail" });
  else await screen.findByRole("button", { name: /Choose/ });
  window.dispatchEvent(new Event("open-app-settings"));
  const view = await screen.findByRole("region", { name: "Settings" });

  const visiblePanel = () => view.querySelector('[role="tabpanel"]:not([hidden])');
  await waitFor(() => expect(view.querySelectorAll(".settings-category").length).toBe(project ? 6 : 5));
  const tabs = new Map(within(view).getAllByRole("tab").map(tab => [tab.getAttribute("data-value"), tab]));

  const pages = project ? ["Agents", "Engines", "Alerts", "Project", "Appearance", "Terminal", "Editor", "Pads", "Shortcuts"] : ["Agents", "Engines", "Alerts", "Appearance", "Terminal", "Editor", "Pads", "Shortcuts"];

  const categories = [...view.querySelectorAll(".settings-category")].map(heading => heading.textContent ?? "");

  if (project) expect(categories[1]).toMatch(/^Project · \S/);
  expect(categories.map(heading => heading.replace(/^Project · \S.*/, "Project"))).toEqual(project ? ["Agents", "Project", "Look and type", "Other devices", "Extensions · everywhere (0)", "roundup"] : ["Agents", "Look and type", "Other devices", "Extensions · everywhere (0)", "roundup"]);

  for (const name of pages) {
    fireEvent.click(tabs.get(name)!);
    await waitFor(() => expect(visiblePanel()?.getAttribute("aria-labelledby")).toBe(tabs.get(name)!.id));
  }

  tabs.get("Agents")!.focus();
  await Promise.resolve();

  for (const [key, names] of [["ArrowDown", pages.slice(1)], ["ArrowUp", pages.slice(0, -1).reverse()]] as const) {
    for (const name of names) {
      fireEvent.keyDown(document.activeElement!, { key });
      const tab = tabs.get(name)!;
      await waitFor(() => expect(document.activeElement).toBe(tab));
      await waitFor(() => expect(tab.getAttribute("aria-selected")).toBe("true"));
      await waitFor(() => expect(visiblePanel()?.getAttribute("aria-labelledby")).toBe(tab.id));
    }
  }

  for (const [page, choice] of [["Appearance", "System"], ["Pads", "Narrow"]] as const) {
    fireEvent.click(tabs.get(page)!);
    const panel = await within(view).findByRole("tabpanel", { name: page });
    const control = await within(panel).findByRole("radio", { name: choice });
    control.focus();
    await waitFor(() => expect(panel.contains(control)).toBe(true));
    expect(document.activeElement).toBe(control);
  }

});

it("u4277a_section_navigation_keeps_unsubmitted_font_text", async () => {
  const { appSettings, saveAppSettings } = await import("./preferences");
  await saveAppSettings({ fontSize: 17 });
  render(() => <App app={createFakeApp()} reducedMotion={() => true} clock={Date.now} />);
  await screen.findByRole("button", { name: /Choose/ });
  window.dispatchEvent(new Event("open-app-settings"));
  fireEvent.click(await screen.findByRole("tab", { name: "Terminal" }));
  fireEvent.input(await screen.findByRole("spinbutton", { name: "Font size" }), { target: { value: "300" } });
  fireEvent.click(screen.getByRole("tab", { name: "Agents" }));
  fireEvent.click(screen.getByRole("tab", { name: "Terminal" }));
  expect((await screen.findByRole<HTMLInputElement>("spinbutton", { name: "Font size" })).value).toBe("300");
  expect(appSettings().fontSize).toBe(17);
});

it("u7887d_no_project_settings_page_opens_in_the_centre", async () => {
  await openTabs({ api: [workstream("w")] });

  openProjectPage("project-settings");
  await new Promise(resolve => setTimeout(resolve, 0));

  expect(screen.queryAllByRole("region").map(region => region.getAttribute("aria-label"))).not.toContain("Project settings");
});
