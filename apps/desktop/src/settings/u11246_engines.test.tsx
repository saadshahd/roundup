import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import type { EnginesStatus } from "@contracts/engines/EnginesStatus";
import type { EngineRow } from "@contracts/engines/EngineRow";
import { afterEach, expect, it, vi } from "vitest";
import { App } from "../App";
import { AppSettings } from "./AppSettings";
import { appSettings } from "./preferences";
import { createFakeApp } from "../testing/fakeApp";
import { goToSetting } from "./place";
import { copy } from "./copy";
import { ToastHost } from "../testing/toastHost";

afterEach(() => { cleanup(); localStorage.clear(); });

const HOUR = 3600;

const now = () => Math.floor(Date.now() / 1000);

const row = (engine: string, label: string, patch: Partial<EngineRow> = {}): EngineRow => ({ engine, label, plan: "Max", installed: true, on: true, free: false, limits: [{ label: "This week", remaining_pct: 91, resets_at: now() + 40 * HOUR, out: false, known: true, runs_out_at: null }], read_at: now() - 60, failed: null, reserved: false, models: [], signed_in: null, install_url: "https://example.com/install", ...patch });

const status = (patch: Partial<EnginesStatus> = {}): EnginesStatus => ({
  pick: { engine: "claude-code", label: "Claude Code", why: { kind: "first", remaining_pct: 91 }, next: null },
  wait: null, engines: [row("claude-code", "Claude Code")], read_at: now() - 60, sessions: [{ engine: "claude-code", count: 12 }], counting_since: null, ...patch,
});

const mount = async (answer: () => EnginesStatus, setup?: (app: ReturnType<typeof createFakeApp>) => void) => {
  const app = createFakeApp();
  app.handlers["engines.status"] = answer;
  setup?.(app);
  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });
  fireEvent.click(await screen.findByRole("tab", { name: "Engines" }));

  return { app, page: within(await screen.findByRole("tabpanel", { name: "Engines" })) };
};

const callsTo = (app: ReturnType<typeof createFakeApp>, method: string) => app.calls.filter(call => call.method === method);

it("u11246a_engines_is_found_by_search_and_by_its_link", async () => {
  const app = createFakeApp();
  app.handlers["engines.status"] = () => status();
  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  const view = await screen.findByLabelText("Settings", { selector: "section" });
  fireEvent.input(within(view).getByRole("searchbox"), { target: { value: "Engines" } });
  await within(view).findByText("New Agents start on Claude Code.");
  fireEvent.input(within(view).getByRole("searchbox"), { target: { value: "" } });
  fireEvent.click(within(view).getByRole("tab", { name: "Agents" }));
  expect(goToSetting("engines", null)).toBeNull();
  expect((await within(view).findByRole("tab", { name: "Engines" })).getAttribute("aria-selected")).toBe("true");
});

it("u11246a_the_page_reads_engines_status_when_it_opens", async () => {
  const read = vi.fn(status);
  const { page } = await mount(read);
  await page.findByText("New Agents start on Claude Code.");
  expect(read).toHaveBeenCalledTimes(1);
});

it("u11246b_the_top_line_names_the_pick_and_its_why", async () => {
  const { page } = await mount(() => status());
  await page.findByText("New Agents start on Claude Code.");
  page.getByText("It is first in your order, with 91% left.");
});

it("u11246b_every_other_engine_out_names_opencode", async () => {
  const { page } = await mount(() => status({ pick: { engine: "opencode", label: "OpenCode", why: { kind: "free" }, next: null } }));
  await page.findByText("New Agents start on OpenCode.");
});

it("u11246b_nothing_startable_says_when_the_first_engine_returns", async () => {
  const { page } = await mount(() => status({ pick: null, wait: { engine: "claude-code", label: "Claude Code", back: now() + 5 * HOUR - 30 } }));
  await page.findByText("No engine can take new work.");
  page.getByText(/^New Agents wait\. Claude Code comes back in 5 hours \(.+\)\.$/);
});

it("u11246c_a_row_shows_a_bar_per_limit_with_left_and_reset", async () => {
  const limits = [{ label: "This week", remaining_pct: 91, resets_at: now() + HOUR, out: false, known: true, runs_out_at: null }, { label: "This month", remaining_pct: 40, resets_at: now() + 2 * HOUR, out: false, known: true, runs_out_at: null }];
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { limits })] }));
  const claude = within(await page.findByRole("group", { name: "Claude Code" }));
  expect(claude.getAllByRole("progressbar").map(bar => bar.getAttribute("aria-label"))).toEqual(["This week", "This month"]);
  claude.getByText("91% left");
  claude.getByText("40% left");
  expect(claude.getAllByText(/^resets /)).toHaveLength(2);
});

it("egp9_signed_out_is_worded_by_the_page", async () => {
  const { page } = await mount(() => status({ pick: { engine: "claude-code", label: "Claude Code", why: { kind: "signedOut" }, next: null } }));
  await page.findByText("First in your order, but not signed in.");
});

it("egp5_a_limit_not_yet_known_is_not_drawn", async () => {
  const limits = [{ label: "This week", remaining_pct: 0, resets_at: 0, out: false, known: false, runs_out_at: null }];
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { limits, read_at: null })] }));
  const claude = within(await page.findByRole("group", { name: "Claude Code" }));
  expect(claude.queryByRole("progressbar")).toBeNull();
  claude.getByText(copy.enginesReading);
});

it("u11246c_an_out_limit_shows_the_tag_and_its_return", async () => {
  const limits = [{ label: "This week", remaining_pct: 0, resets_at: now() + HOUR, out: true, known: true, runs_out_at: null }];
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { limits })] }));
  const claude = within(await page.findByRole("group", { name: "Claude Code" }));
  claude.getByText("out");
  claude.getByText(/^back /);
  expect(claude.queryByRole("progressbar")).toBeNull();
});

it("u11246c_antigravity_shows_one_bar_per_group", async () => {
  const limits = ["Gemini, this week", "Claude and GPT, this week"].map(label => ({ label, remaining_pct: 70, resets_at: now() + HOUR, out: false, known: true, runs_out_at: null }));
  const { page } = await mount(() => status({ engines: [row("antigravity", "Antigravity", { limits })] }));
  const group = within(await page.findByRole("group", { name: "Antigravity" }));
  expect(group.getAllByRole("progressbar").map(bar => bar.getAttribute("aria-label"))).toEqual(["Gemini, this week", "Claude and GPT, this week"]);
});

it("u11246c_opencode_reads_free_models_no_limit", async () => {
  const { page } = await mount(() => status({ engines: [row("opencode", "OpenCode", { free: true, limits: [] })] }));
  const group = within(await page.findByRole("group", { name: "OpenCode" }));
  group.getByText("Free models · no limit");
  expect(group.queryByRole("progressbar")).toBeNull();
});

it("u11246d_a_reading_row_shows_reading_in_place_of_bars", async () => {
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { limits: [], read_at: null }), row("codex", "Codex")] }));
  const reading = within(await page.findByRole("group", { name: "Claude Code" }));
  reading.getByText("Reading…");
  expect(reading.queryByRole("progressbar")).toBeNull();
  expect(within(page.getByRole("group", { name: "Codex" })).getAllByRole("progressbar")).toHaveLength(1);
});

it("u11246d_a_failed_read_keeps_the_last_percent_and_time", async () => {
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { failed: "no answer in time", read_at: now() - 600 }), row("codex", "Codex")] }));
  const failed = within(await page.findByRole("group", { name: "Claude Code" }));
  failed.getByText(/^Couldn't read just now\. At \d\d:\d\d, 91% was left\.$/);
  within(page.getByRole("group", { name: "Codex" })).getByText("91% left");
});

it("u11246d_a_missing_engine_is_not_installed_with_a_disabled_switch", async () => {
  const { page } = await mount(() => status({ engines: [row("codex", "Codex", { installed: false, on: false, limits: [], read_at: null })] }));
  const missing = within(await page.findByRole("group", { name: "Codex" }));
  missing.getByText("Not installed");
  expect(missing.getByRole("switch").hasAttribute("disabled") || missing.getByRole("switch").getAttribute("aria-disabled") === "true").toBe(true);
});

it("u11246d_read_again_calls_engines_read_once_and_is_disabled_while_it_runs", async () => {
  let release: (() => void) | undefined;

  const reread = vi.fn(() => new Promise<EnginesStatus>(resolve => { release = () => resolve(status()); }));
  const { page } = await mount(() => status(), fake => { fake.handlers["engines.read"] = reread; });

  await page.findByText(/^Read \d\d:\d\d from each engine$/);

  const busy = () => { const button = screen.queryByLabelText("Read again");

 return button?.hasAttribute("disabled") === true || button?.getAttribute("aria-disabled") === "true"; };

  fireEvent.click(page.getByRole("button", { name: "Read again" }));
  await waitFor(() => expect(busy()).toBe(true));
  fireEvent.click(screen.getByLabelText("Read again"));
  expect(reread).toHaveBeenCalledTimes(1);
  release?.();
  await waitFor(() => expect(busy()).toBe(false));
});

it("u11246e_the_switch_calls_engines_set_on_and_the_row_follows", async () => {
  let on = true;

  const { app, page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { on })] }), fake => {
    fake.handlers["engines.setOn"] = params => { on = params.on;

 return null; };
  });

  const toggle = await page.findByRole("switch");
  expect(toggle.getAttribute("aria-checked")).toBe("true");
  fireEvent.click(toggle);
  await waitFor(() => expect(page.getByRole("switch").getAttribute("aria-checked")).toBe("false"));
  expect(callsTo(app, "engines.setOn").map(call => call.params)).toEqual([{ engine: "claude-code", on: false }]);
});

it("u11246f_the_sections_start_folded_and_open_by_keyboard", async () => {
  const { page } = await mount(() => status());

  for (const name of ["How roundup picks", "Last 7 days"]) {
    const trigger = await page.findByRole("button", { name });
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
    trigger.focus();
    fireEvent.keyDown(trigger, { key: "Enter" });
    fireEvent.click(trigger);
    await waitFor(() => expect(page.getByRole("button", { name }).getAttribute("aria-expanded")).toBe("true"));
  }
});

it("u11246f_how_roundup_picks_lists_the_four_rules_and_the_order", async () => {
  const { page } = await mount(() => status());
  fireEvent.click(await page.findByRole("button", { name: "How roundup picks" }));

  for (const rule of ["Your order", "Out means skip", "OpenCode last", "Off means never"]) expect(await page.findByText(rule)).toBeTruthy();
  page.getByText(copy.enginesRuleMostLine);
});

it("u11246f_last_7_days_lists_agents_started_per_engine", async () => {
  const { page } = await mount(() => status({ sessions: [{ engine: "claude-code", count: 12 }, { engine: "opencode", count: 1 }] }));
  fireEvent.click(await page.findByRole("button", { name: "Last 7 days" }));
  const list = await page.findByRole("list", { name: "Last 7 days" });
  expect(within(list).getAllByRole("listitem").map(item => item.textContent)).toEqual(["Claude Code12 agents", "opencode1 agent"]);
});

it("u11246f_the_title_says_since_when_for_the_first_seven_days", async () => {
  const since = Date.now() - 2 * 86_400_000;
  const { page } = await mount(() => status({ counting_since: since }));
  const day = new Date(since).toLocaleDateString("en-GB", { day: "numeric", month: "short" });
  await page.findByRole("button", { name: `Last 7 days · since ${day}` });
});

it("u11246f_the_title_drops_since_after_seven_days", async () => {
  const { page } = await mount(() => status({ counting_since: Date.now() - 8 * 86_400_000 }));
  await page.findByRole("button", { name: "Last 7 days" });
});

it("u11246f_an_unreadable_count_shows_not_known_and_a_zero_keeps_its_row", async () => {
  const { page } = await mount(() => status({ sessions: [{ engine: "claude-code", count: 0 }, { engine: "opencode", count: null }] }));
  fireEvent.click(await page.findByRole("button", { name: "Last 7 days" }));
  const list = await page.findByRole("list", { name: "Last 7 days" });
  expect(within(list).getAllByRole("listitem").map(item => item.textContent)).toEqual(["Claude Code0 agents", "opencodeNot known"]);
});

it("u11246g_the_project_page_has_no_models_group_and_reads_worktrees", async () => {
  const { seedApp } = await import("../testing/seeds");
  render(() => <App app={seedApp("empty-project", Date.now()).app} reducedMotion={() => true} clock={Date.now} />);
  await screen.findByRole("tree", { name: "Rail" });
  window.dispatchEvent(new Event("open-app-settings"));
  const view = await screen.findByRole("region", { name: "Settings" });
  const tab = within(view).getByRole("tab", { name: "Worktrees" });
  fireEvent.click(tab);
  await within(view).findByRole("group", { name: "Worktrees" });
  expect(within(view).queryAllByRole("group").every(group => group.getAttribute("aria-label") !== "Models")).toBe(true);
  expect(within(view).queryByRole("button", { name: /Engine|Effort/ })).toBeNull();
});

it("u11246g_the_agents_engine_defaults_to_automatic", async () => {
  const spawn = vi.fn();
  await mount(() => status(), fake => { fake.handlers["agent.spawn"] = spawn; });
  fireEvent.click(screen.getByRole("tab", { name: "Agents" }));
  const panel = within(await screen.findByRole("tabpanel", { name: "Agents" }));
  await panel.findByRole("button", { name: "Engine Automatic" });
  panel.getByText(copy.engineHint);
  expect(panel.queryByRole("button", { name: /^Model / })).toBeNull();
  expect(appSettings().engine).toBe("");
  expect(spawn).not.toHaveBeenCalled();
});

const ordered = () => status({ engines: [row("claude-code", "Claude Code"), row("codex", "Codex"), row("opencode", "OpenCode", { free: true, limits: [] })] });

it("u11246h_the_rows_follow_the_kept_order_with_opencode_last_and_fixed", async () => {
  const { page } = await mount(ordered);
  const names = (await page.findAllByRole("group", { name: /^(Claude Code|Codex|OpenCode)$/ })).map(group => group.getAttribute("aria-label"));
  expect(names).toEqual(["Claude Code", "Codex", "OpenCode"]);
  const handles = page.getAllByRole("button", { name: /^Move / }).map(handle => handle.getAttribute("aria-label"));
  expect(handles).toEqual(["Move Claude Code", "Move Codex"]);
});

it("u11246h_a_keyboard_move_calls_engines_set_order_once", async () => {
  const { app, page } = await mount(ordered);
  fireEvent.keyDown(await page.findByRole("button", { name: "Move Codex" }), { key: "ArrowUp", altKey: true });
  await waitFor(() => expect(callsTo(app, "engines.setOrder").map(call => call.params)).toEqual([{ order: ["codex", "claude-code", "opencode"] }]));
});

const ei2Rows = [
  row("claude-code", "Claude Code", { on: false }),
  row("codex", "Codex", { limits: [{ label: "This week", remaining_pct: 0, resets_at: now() + HOUR, out: true, known: true, runs_out_at: null }] }),
  row("agy", "Antigravity", { limits: [], read_at: null }),
  row("opencode", "OpenCode", { installed: false }),
  row("mystery", "Mystery"),
];

it("ei2_each_engine_row_shows_its_own_icon_in_every_state", async () => {
  const { page } = await mount(() => status({ engines: ei2Rows }));

  const mark = async (name: string) => {
    const icon = (await page.findByRole("group", { name })).querySelector(".settings-engine-name")?.firstElementChild;

    return `${icon?.getAttribute("src")}${icon?.getAttribute("style")}${icon?.getAttribute("class")}`;
  };

  expect(await mark("Claude Code")).toContain("claude-color");
  expect(await mark("Codex")).toContain("openai");
  expect(await mark("Antigravity")).toContain("antigravity-color");
  expect(await mark("OpenCode")).toContain("opencode");
  expect(await mark("Mystery")).toContain("lucide-terminal");
});

it("ei2_the_icon_adds_no_accessible_name", async () => {
  const { page } = await mount(() => status({ engines: ei2Rows }));

  for (const { label } of ei2Rows) {
    const group = await page.findByRole("group", { name: label });

    expect(group.querySelector(".settings-engine-name")?.textContent).toBe(label);
    expect(within(group).queryAllByRole("img")).toHaveLength(0);
  }
});
