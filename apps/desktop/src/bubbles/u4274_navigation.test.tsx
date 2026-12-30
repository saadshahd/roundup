import { chooseFooter } from "../rail/railFixture";
import { flush } from "solid-js";
import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountNavigation } from "../testing/navigationFixture";
import { openProjectPage } from "../testing/menuProbe";
import { openSwitcher } from "../switcher/switcherFixture";
import { answerQuestion } from "../shelf/bulkQuestionHarness";
import { agent, door, info } from "../testing/nodes";
import { notices } from "../testing/notices";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

it.each([{ source: "keyboard", selection: "home" }, { source: "menu", selection: "a1" }, { source: "bar", selection: null }, { source: "keyboard", selection: "empty" }])("u4313a_bar_plus_opens_once_and_focuses: $source $selection", async ({ source, selection }) => {
  const { daemon, connected, shells, emulators } = await mountNavigation(selection === "empty", 0, 2);

  if (selection !== "empty") connected().rail.select(selection);
  flush();

  const owner = selection === "empty" ? null : "home";
  daemon.handlers["terminal.open"] = () => { shells.push(info("shell", { owner: owner ?? "/p" }));

    return { terminal_id: "shell" }; };

  if (source === "keyboard") window.dispatchEvent(new KeyboardEvent("keydown", { key: "t", code: "KeyT", metaKey: true, bubbles: true }));
  else if (source === "menu") openProjectPage("action:chord:⌘T", "/p");
  else fireEvent.click(within(screen.getByLabelText("Terminals", { selector: '[role="group"]' })).getByRole("button", { name: "New Terminal" }));
  await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("shell"));
  expect(daemon.calls.filter(call => call.method === "terminal.open").map(call => call.params)).toEqual([{ workstream: owner, cols: 100, rows: 30 }]);
  expect(daemon.calls.filter(call => ["rail.createWorkstream", "rail.startDoor", "agent.spawn"].includes(call.method))).toHaveLength(0);
  expect(emulators.made.has("shell")).toBe(true);
  expect(document.querySelector('.bubble[data-bubble="shell"]')).not.toBeNull();
  expect(document.querySelector('.terminal-tabs[role="group"]')).toBeTruthy();
});

it("u4313a_empty_terminal_bar_keeps_new_terminal_available", async () => {
  const { connected, daemon, shells, emulators } = await mountNavigation(true, 0, 2);
  const portal = document.querySelector(".resource-agent");
  const initial = screen.getByLabelText("Terminals", { selector: '[role="group"]' });
  expect(within(initial).getAllByRole("button")).toEqual([within(initial).getByRole("button", { name: "New Terminal" })]);
  fireEvent.keyDown(document, { key: "Tab" });
  flush();
  within(initial).getByRole("button", { name: "New Terminal" }).focus();
  expect(await screen.findByRole("tooltip")).toBeDefined();
  expect(daemon.calls.filter(call => ["terminal.open", "agent.spawn", "rail.createWorkstream", "rail.startDoor"].includes(call.method))).toHaveLength(0);
  shells.push(info("shell", { owner: "/p" }));
  await connected().rail.refresh({ terminals: true });
  const bar = await screen.findByLabelText("Terminals", { selector: '[role="group"]' });
  fireEvent.click(document.querySelector('.terminal-tab[data-bubble="shell"]')!);
  flush();
  await waitFor(() => expect(emulators.made.has("shell")).toBe(true));
  fireEvent.click(document.querySelector('.terminal-tab[data-bubble="shell"]')!);
  flush();
  expect(document.querySelector('.terminal-tabs[role="group"]')).toBe(bar);
  shells[0] = info("shell", { owner: "/p", running: false, exit_code: 0 });
  await connected().rail.refresh({ terminals: true });
  expect(document.querySelector('.terminal-tab[data-bubble="shell"]')).not.toBeNull();
  shells.splice(0);
  await connected().rail.refresh({ terminals: true });
  expect(screen.getByLabelText("Terminals", { selector: '[role="group"]' })).toBe(initial);
  expect(document.querySelector(".resource-agent")).toBe(portal);
  expect(daemon.calls.filter(call => ["terminal.close", "terminal.write"].includes(call.method))).toHaveLength(0);
});

it("u4274c_terminal_bar_follows_eligible_terminals_on_selection", async () => {
  const { connected, daemon, nodes, shells } = await mountNavigation(false, 0, 2);
  shells.push(info("shell", { owner: "home" }));
  nodes.push({ ...nodes[0]!, id: "other", name: "Other", order: 20 });
  await connected().rail.refresh({ terminals: true });
  connected().rail.select("a1");
  flush();
  await waitFor(() => expect(document.querySelector('.terminal-tab[data-bubble="shell"]')).not.toBeNull());
  const bar = document.querySelector(".terminal-tabs");
  connected().rail.select("other");
  flush();
  expect(document.querySelectorAll(".terminal-tab")).toHaveLength(0);
  expect(document.querySelector(".terminal-tabs")).toBe(bar);
  connected().rail.select("a1");
  flush();
  expect(document.querySelector('.terminal-tab[data-bubble="shell"]')).not.toBeNull();
  expect(daemon.calls.filter(call => call.method === "terminal.close")).toHaveLength(0);
});

it("u524_a_failed_empty_project_open_can_be_retried", async () => {
  const { daemon, shells } = await mountNavigation(true, 0, 2);
  daemon.handlers["terminal.open"] = () => { throw new Error("cannot open"); };

  const action = document.querySelector<HTMLButtonElement>(".terminal-new")!;
  fireEvent.click(action);
  flush();
  await waitFor(() => expect(notices("alert")).not.toHaveLength(0));
  await waitFor(() => expect(document.activeElement).toBe(action));
  daemon.handlers["terminal.open"] = () => {
    shells.push(info("shell", { owner: "/p" }));

    return { terminal_id: "shell" };
  };

  fireEvent.click(action);
  flush();
  await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("shell"));
  expect(daemon.calls.filter(call => call.method === "terminal.open").map(call => call.params)).toEqual([{ workstream: null, cols: 100, rows: 30 }, { workstream: null, cols: 100, rows: 30 }]);
  expect(notices("alert")).toHaveLength(0);
});

it("u4313a_closing_the_last_terminal_returns_focus_to_plus", async () => {
  const { connected, daemon, shells } = await mountNavigation(true, 0, 2);
  shells.push(info("shell", { owner: "/p" }));
  await connected().rail.refresh({ terminals: true });
  daemon.handlers["terminal.close"] = () => { shells.splice(0);

    return null; };

  const close = document.querySelector<HTMLButtonElement>('.terminal-tab-pair[data-bubble="shell"] button:last-of-type')!;
  close.focus();
  fireEvent.click(close);
  flush();
  await answerQuestion(true);
  await waitFor(() => expect(document.activeElement).toBe(document.querySelector(".terminal-new")));
  expect(within(screen.getByLabelText("Terminals", { selector: '[role="group"]' })).getAllByRole("button")).toEqual([document.querySelector(".terminal-new")]);
  expect(daemon.calls.filter(call => call.method === "terminal.close").map(call => call.params)).toEqual([{ id: "shell" }]);
});

it.each([...["home", "a1", null, "empty"].map(selection => ({ source: "keyboard", selection })), { source: "footer", selection: "a1" }])("u4313a_rail_agent_uses_the_new_agent_action: $source $selection", async ({ source, selection }) => {
  const { daemon, connected, nodes } = await mountNavigation(selection === "empty", 0, 2);

  if (selection !== "empty") connected().rail.select(selection);
  flush();
  const parent = null;
  daemon.handlers["agent.spawn"] = () => {
    const spawned = agent("fresh", "idle", "starting", { parent });
    nodes.push(spawned);
    queueMicrotask(() => daemon.emit({ actor: { kind: "user", id: "you", parent: null }, name: "rail.changed" }));

    return spawned;
  };

  if (source === "keyboard") window.dispatchEvent(new KeyboardEvent("keydown", { key: "n", code: "KeyN", metaKey: true, bubbles: true }));
  else await chooseFooter("Agent");
  await waitFor(() => expect(connected().rail.selected()).toBe("fresh"));
  expect(daemon.calls.filter(call => ["agent.spawn", "terminal.open", "rail.createWorkstream"].includes(call.method))).toEqual([
    { method: "agent.spawn", params: { cwd: "/p", prompt: null, parent, model: null, effort: null, cols: 100, rows: 30 } },
  ]);
});

it("u4277c_hidden_project_terminals_never_report_empty", async () => {
  const { connected, shells } = await mountNavigation(true, 0, 2);
  shells.push(info("shell", { owner: "other" }));
  await connected().rail.refresh({ terminals: true });
  const bar = await screen.findByLabelText("Terminals", { selector: '[role="group"]' });
  expect(within(bar).queryByRole("status")).toBeNull();
});

it.each(["home", "a1", null, "empty", "root-agent"])("u4453c_command_menu_opens_once_and_focuses: %s", async selection => {
  const { connected, daemon, nodes, shells, emulators } = await mountNavigation(selection === "empty" || selection === "root-agent", 0, 2);

  if (selection === "root-agent") {
    nodes.push(agent("root-agent", "idle", "ready"));
    shells.push(info("unrelated", { owner: "/p" }));
    await connected().rail.refresh({ terminals: true });
  }

  if (selection !== "empty") connected().rail.select(selection);
  flush();
  const selected = connected().rail.selected();
  const owner = selection === "empty" || selection === "root-agent" ? null : "home";
  daemon.handlers["terminal.open"] = () => {
    shells.push(info("shell", { owner: owner ?? "/p" }));

    return { terminal_id: "shell" };
  };

  if (selection === "a1" || selection === "root-agent") await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe(`t-${selection}`));

  openSwitcher();
  const field = await screen.findByRole("combobox");
  await waitFor(() => expect(document.activeElement).toBe(field));
  fireEvent.input(field, { target: { value: "New Terminal" } });
  flush();
  const option = await screen.findByRole("option", { name: /New Terminal/ });
  expect(option).toBeDefined();
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  flush();
  await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("shell"));
  expect(daemon.calls.filter(call => call.method === "terminal.open").map(call => call.params)).toEqual([{ workstream: owner, cols: 100, rows: 30 }]);
  expect(emulators.made.has("shell")).toBe(true);
  expect(document.querySelectorAll('.bubble[data-bubble="shell"]')).toHaveLength(1);
  expect(connected().rail.selected()).toBe(selected);

  if (selection === "root-agent") {
    expect(document.querySelector('.terminal-tab[data-bubble="unrelated"]')).toBeNull();
    connected().rail.select(null);
    flush();
    expect(document.querySelector('.terminal-tab[data-bubble="shell"]')).not.toBeNull();
    connected().rail.select(selected);
    flush();
    expect(document.querySelector('.terminal-tab[data-bubble="shell"]')).toBeNull();
  }
});

it.each([false, true])("u4453c_terminal_bar_stays_in_every_view: populated %s", async populated => {
  const { connected, nodes, shells } = await mountNavigation(!populated, 0, 2);

  const holds = (shown: boolean) => {
    flush();
    const bar = screen.getByLabelText("Terminals", { selector: '[role="group"]' });
    expect(within(bar).getByRole("button", { name: "New Terminal" }).hasAttribute("disabled")).toBe(false);
    expect(bar.querySelector('.terminal-tab[data-bubble="shell"]') !== null).toBe(shown);
  };

  if (populated) {
    nodes.push(door("supervisor", "idle", "Ready", { parent: "home" }));
    shells.push(info("shell", { owner: "home", title: "shell" }));
    await connected().rail.refresh({ terminals: true });

    for (const selection of ["a1", "supervisor", "home", null]) {
      connected().rail.select(selection);
      holds(selection !== null);
    }

    connected().rail.select("home");
  } else holds(false);

  for (const view of ["inbox", "resources"] as const) {
    connected().showView(view);
    holds(populated);
  }

  connected().showView("terminal-tabs");
  connected().rail.select(null);
  flush();
});

it("u4453c_new_terminal_keeps_a_saved_name_draft", async () => {
  const { connected, shells, daemon } = await mountNavigation(false, 0, 2);
  shells.push(info("saved", { owner: "home", title: "zsh" }));
  await connected().rail.refresh({ terminals: true });
  connected().rail.select("home");
  flush();
  const tab = document.querySelector<HTMLElement>('.terminal-tab[data-bubble="saved"]')!;
  fireEvent.dblClick(tab);
  flush();
  const field = await screen.findByLabelText("Terminal name", { selector: "input" });
  const text = "  saved e\u0301 🫧  "; // taste-skill-ignore: Unicode draft preservation probe.
  fireEvent.input(field, { target: { value: text } });
  flush();
  fireEvent.keyDown(field, { key: "Escape" });
  flush();
  await waitFor(() => expect(document.activeElement?.getAttribute("data-bubble")).toBe("saved"));
  shells[0] = { ...shells[0]!, running: false, exit_code: 0 };
  await connected().rail.refresh({ terminals: true });
  const retained = connected().drafts.list();
  daemon.handlers["terminal.open"] = () => {
    shells.push(info("new", { owner: "home" }));

    return { terminal_id: "new" };
  };

  fireEvent.click(screen.getByLabelText("New Terminal", { selector: "button" }));
  flush();
  await waitFor(() => expect(document.activeElement?.getAttribute("data-terminal")).toBe("new"));
  expect(connected().drafts.list()).toEqual(retained);
  expect(connected().drafts.list()).toEqual([expect.objectContaining({ destination: { surface: "bubbles", object: shells[0]!.incarnation, recipient: "saved" }, value: { name: text, base: "zsh" } })]);
  expect(daemon.calls.filter(call => ["terminal.open", "terminal.close", "terminal.write"].includes(call.method))).toEqual([{ method: "terminal.open", params: { workstream: "home", cols: 100, rows: 30 } }]);
});

it.skipIf(!process.env.ROUNDUP_CAPTURES?.includes("U4453c"))("u4453c_rendered_root_agent_new_terminal", async () => {
  const { mkdirSync, writeFileSync } = await import("node:fs");
  const { join } = await import("node:path");
  const { captureDir } = await import("../testing/captures");
  const { openLane } = await import("../todos/laneBrowser");
  const { startAppServer } = await import("../testing/appServer");
  const baseline = process.env.ROUNDUP_BASELINE_ROOT ? await startAppServer({ root: process.env.ROUNDUP_BASELINE_ROOT }) : null;
  const page = await openLane(1512, "dark", "u4453c-root-agent");
  const origin = await page.evaluate<string>("location.origin");

  try {
    for (const [side, url] of [...(baseline ? [["base", baseline.resolvedUrls.local[0]]] : []), ["head", origin]]) {
      await page.evaluate("localStorage.clear()");
      await page.browser("open", new URL("/harness.html?seed=agents-10", url).href);
      await page.until("!!window.__fake && !!document.querySelector('[data-id=agent-3]')");
      await page.browser("click", "[data-id=agent-3]");
      await page.until("document.querySelector('[data-id=agent-3]').hasAttribute('data-selected')");
      await page.browser("press", "Meta+k");
      await page.until("!!document.querySelector('.hint-line.leader')");
      await page.browser("press", "k");
      await page.until("document.activeElement?.getAttribute('role') === 'combobox'");
      await page.browser("fill", "[role=combobox]", "New Terminal");
      await page.until("!!document.querySelector('[role=option]')");
      await page.browser("press", "Enter");
      await page.until("window.__fake.app.calls.filter(c => c.method === 'terminal.open').length === 1 && !document.querySelector('[role=combobox]')");

      if (side === "head") await page.until("document.activeElement?.closest('.bubble') !== null");
      await page.evaluate("document.fonts.ready.then(() => true)");
      const output = join(captureDir("U4453c")!, side!);
      mkdirSync(output, { recursive: true });
      const observed = await page.evaluate<{ checks: unknown }>("({checks:window.__checks(), selected:document.querySelector('.rail-row[data-selected]')?.dataset.id, focused:document.activeElement?.closest('.bubble')?.dataset.bubble, shown:[...document.querySelectorAll('.bubble:not([hidden])')].map(b=>b.dataset.bubble), calls:window.__fake.app.calls.filter(c=>c.method==='terminal.open')})");
      writeFileSync(join(output, "root-agent.checks.json"), JSON.stringify(observed.checks, null, 2));
      writeFileSync(join(output, "root-agent.observation.json"), JSON.stringify({ ...observed, checks: undefined }, null, 2));
      await page.browser("screenshot", join(output, "root-agent.png"));

      if (side === "head") expect(observed).toMatchObject({ selected: "agent-3", calls: [{ method: "terminal.open", params: { workstream: null, cols: 100, rows: 30 } }] });
      await page.evaluate("localStorage.clear()");
      await page.browser("open", new URL("/harness.html?seed=tree-40", url).href);
      await page.until("!!window.__fake && !!document.querySelector('[data-id=migrate]')");
      await page.browser("click", "[data-id=migrate]");
      await page.until("document.querySelector('[data-id=migrate]').hasAttribute('data-selected')");
      await page.evaluate("window.__fake.app.handlers['terminal.open'] = () => { throw new Error('Cannot open Terminal: the shell could not start. Check the shell configuration and retry New Terminal.'); }; true");
      await page.until("!!document.querySelector('.terminal-new')");
      await page.browser("click", ".terminal-new");
      await page.until("document.querySelector('.app-toast [role=alert]')?.textContent.includes('Check the shell configuration')");
      writeFileSync(join(output, "root-agent-dense-open-failure.checks.json"), JSON.stringify(await page.evaluate("window.__checks()"), null, 2));
      await page.browser("screenshot", join(output, "root-agent-dense-open-failure.png"));
    }
  } finally {
    await page.close();
    await baseline?.close();
  }
}, 120_000);
