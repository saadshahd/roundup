import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import type { EnginesStatus } from "@contracts/engines/EnginesStatus";
import type { EngineLimit } from "@contracts/engines/EngineLimit";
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

const limit = (patch: Partial<EngineLimit> = {}): EngineLimit => ({ label: "This week", known: true, remaining_pct: 91, resets_at: now() + 40 * HOUR, out: false, runs_out_at: null, ...patch });

const row = (engine: string, label: string, patch: Partial<EngineRow> = {}): EngineRow => ({ engine, label, plan: "Max", installed: true, on: true, free: false, limits: [limit()], read_at: now() - 60, failed: null, reserved: false, models: ["Opus", "Haiku"], signed_in: true, install_url: "https://example.com/install", ...patch });

const status = (patch: Partial<EnginesStatus> = {}): EnginesStatus => ({
  pick: { engine: "claude-code", label: "Claude Code", why: { kind: "first", remaining_pct: 91 }, next: "Codex" },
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
  await within(view).findByText("Your next Agent starts on Claude Code");
  fireEvent.input(within(view).getByRole("searchbox"), { target: { value: "" } });
  fireEvent.click(within(view).getByRole("tab", { name: "Agents" }));
  expect(goToSetting("engines", null)).toBeNull();
  expect((await within(view).findByRole("tab", { name: "Engines" })).getAttribute("aria-selected")).toBe("true");
});

it("u11246a_the_page_reads_engines_status_when_it_opens", async () => {
  const read = vi.fn(status);
  const { page } = await mount(read);
  await page.findByText("Your next Agent starts on Claude Code");
  expect(read).toHaveBeenCalledTimes(1);
});

it("egp12_the_top_line_names_the_pick_its_why_and_who_takes_over", async () => {
  const { page } = await mount(() => status());
  await page.findByText("Your next Agent starts on Claude Code");
  page.getByText("First in your order, with 91% left.");
  page.getByText("Codex takes over when it runs out.");
});

it("egp12_a_skipped_engine_is_named_with_its_return", async () => {
  const until = now() + 3 * 86_400;
  const { page } = await mount(() => status({ pick: { engine: "codex", label: "Codex", why: { kind: "skipped", label: "Claude Code", reserved: false, until }, next: null } }));
  await page.findByText(/^Claude Code is out until .+, so Codex is next in your order\.$/);
  expect(page.queryByText(/takes over/)).toBeNull();
});

it("u11246b_nothing_startable_says_when_the_first_engine_returns", async () => {
  const { page } = await mount(() => status({ pick: null, wait: { engine: "claude-code", label: "Claude Code", back: now() + 5 * HOUR - 30 } }));
  await page.findByText("No engine can start an Agent");
  page.getByText(/^New Agents wait for Claude Code, back .+, in 5 hours\.$/);
});

it("egp9_signed_out_is_worded_by_the_page", async () => {
  const { page } = await mount(() => status({ pick: { engine: "claude-code", label: "Claude Code", why: { kind: "signedOut" }, next: null } }));
  await page.findByText("First in your order, but not signed in.");
});

it("egp14_every_limit_shows_its_bar_percent_and_reset", async () => {
  const limits = [limit({ label: "5 hours" }), limit({ label: "This month", remaining_pct: 40 })];
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { limits })] }));
  const claude = within(await page.findByRole("group", { name: "Claude Code" }));
  expect(claude.getAllByRole("progressbar").map(bar => bar.getAttribute("aria-label"))).toEqual(["5 hours", "This month"]);
  claude.getByText("91% left");
  claude.getByText("40% left");
  expect(claude.getAllByText(/^resets /)).toHaveLength(2);
});

it("egp14_an_unread_limit_is_never_a_percent", async () => {
  const limits = [limit({ known: false, remaining_pct: 0 })];
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { limits, read_at: null }), row("codex", "Codex", { limits, read_at: null, failed: "no answer in time" })] }));
  const unread = within(await page.findByRole("group", { name: "Claude Code" }));
  unread.getByText("Not read yet");
  const failed = within(page.getByRole("group", { name: "Codex" }));
  failed.getByText("Not known");
  expect([...unread.queryAllByText(/% left/), ...failed.queryAllByText(/% left/)]).toEqual([]);
});

it("egp14_a_failed_read_keeps_the_last_percent_and_time", async () => {
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { failed: "no answer in time", read_at: now() - 600 })] }));
  const failed = within(await page.findByRole("group", { name: "Claude Code" }));
  failed.getByText("Couldn't read: no answer in time");
  failed.getByText("91% left");
  failed.getByText(/^at \d\d:\d\d$/);
});

it.each([
  ["Off", { on: false, signed_in: false }],
  ["Not signed in", { signed_in: false, failed: "no answer in time" }],
  ["No limit. Used when nothing else can start.", { free: true, limits: [] }],
  ["Skipped while it is out", { limits: [limit({ remaining_pct: 0, out: true })], reserved: true }],
  ["Gemini is out, the rest can start", { limits: [limit({ label: "Gemini, this week", remaining_pct: 0, out: true }), limit({ label: "Claude and GPT, this week" })] }],
  ["Skipped: the last 5% is kept for other work", { limits: [limit({ remaining_pct: 4, runs_out_at: now() + HOUR })], reserved: true }],
  ["12 Agents in 7 days", {}],
] satisfies [string, Partial<EngineRow>][])("egp13_a_row_says_one_thing_%s", async (text, patch) => {
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", patch)] }));
  within(await page.findByRole("group", { name: "Claude Code" })).getByText(text);
});

it("egp13_a_limit_that_runs_out_before_it_resets_says_when", async () => {
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { limits: [limit({ runs_out_at: now() + 2 * 86_400 })] })] }));
  await page.findByText(/^Runs out about \w{3},? \d\d:\d\d$/);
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

  await page.findByText(/^Read \d\d:\d\d$/);

  const busy = () => { const button = screen.queryByLabelText("Read limits again");

 return button?.hasAttribute("disabled") === true || button?.getAttribute("aria-disabled") === "true"; };

  fireEvent.click(page.getByRole("button", { name: "Read limits again" }));
  await waitFor(() => expect(busy()).toBe(true));
  fireEvent.click(screen.getByLabelText("Read limits again"));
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

it("u11246f_a_row_says_since_when_for_the_first_seven_days", async () => {
  const since = Date.now() - 2 * 86_400_000;
  const { page } = await mount(() => status({ counting_since: since }));
  await page.findByText(`12 Agents since ${new Date(since).toLocaleDateString("en-GB", { day: "numeric", month: "short" })}`);
});

it("u11246f_an_unreadable_count_is_not_known_and_a_zero_is_zero", async () => {
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code"), row("codex", "Codex")], sessions: [{ engine: "claude-code", count: 0 }, { engine: "codex", count: null }] }));
  await page.findByText("0 Agents in 7 days");
  within(page.getByRole("group", { name: "Codex" })).getByText("Agent count not known");
});

it("egp15_the_facts_open_and_close_from_the_row", async () => {
  const { page } = await mount(() => status({ engines: [row("claude-code", "Claude Code", { on: false })] }));
  fireEvent.click(await page.findByRole("button", { name: "More about Claude Code" }));
  const less = await page.findByRole("button", { name: "Less about Claude Code" });
  expect(less.getAttribute("aria-expanded")).toBe("true");
  page.getByText("12 Agents in 7 days");
  page.getByText("Opus, Haiku");
  page.getByText("Signed in, Max");
  fireEvent.click(less);
  const more = await page.findByRole("button", { name: "More about Claude Code" });
  expect(more.getAttribute("aria-expanded")).toBe("false");
  expect(page.queryAllByRole("definition")).toHaveLength(0);
});

it("egp16_sign_in_starts_the_engines_own_sign_in_and_shows_its_terminal", async () => {
  const { app, page } = await mount(() => status({ engines: [row("codex", "Codex", { signed_in: false })] }), fake => {
    fake.handlers["engines.signIn"] = () => ({ terminal_id: "t9" });
    fake.handlers["terminal.show"] = () => null;
  });

  fireEvent.click(await page.findByRole("button", { name: "Sign in to Codex in a Terminal" }));
  await waitFor(() => expect(callsTo(app, "terminal.show").map(call => call.params)).toEqual([{ id: "t9" }]));
  expect(callsTo(app, "engines.signIn").map(call => call.params)).toEqual([{ engine: "codex" }]);
  await waitFor(() => expect(screen.queryAllByRole("progressbar")).toHaveLength(0));
});

it("egp16_install_opens_the_makers_page", async () => {
  const opened = vi.fn(async () => {});
  const { page } = await mount(() => status({ engines: [row("codex", "Codex", { installed: false, limits: [], read_at: null })] }), fake => { fake.openTarget = opened; });
  fireEvent.click(await page.findByRole("button", { name: "How to install Codex" }));
  await waitFor(() => expect(opened).toHaveBeenCalledWith({ kind: "url", url: "https://example.com/install" }));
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
    const icon = (await page.findByRole("group", { name })).querySelector(".engine-logo")?.firstElementChild;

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

    expect(group.querySelector(".engine-name")?.textContent).toBe(label);
    expect(within(group).queryAllByRole("img")).toHaveLength(0);
  }
});

it("egp17_a_keyboard_move_says_the_new_place", async () => {
  let order = ["claude-code", "codex", "opencode"];

  const { page } = await mount(() => ({ ...ordered(), engines: ordered().engines.toSorted((a, b) => order.indexOf(a.engine) - order.indexOf(b.engine)) }), fake => {
    fake.handlers["engines.setOrder"] = params => { order = params.order;

 return null; };
  });

  const handle = await page.findByRole("button", { name: "Move Codex" });
  handle.focus();
  fireEvent.keyDown(handle, { key: "ArrowUp", altKey: true });
  await page.findByText("Codex moved to 1 of 3.");
});
