import { afterEach, expect, it, vi } from "vitest";
import { createSwitchProbe } from "./switch";
import { listedTerminalNames, openInit, runSwitchWorkload, summarize } from "./switch_run";
import { door, info } from "../testing/nodes";

it("sp4_summary_discards_the_warm_up_and_ranks_by_nearest_rank", () => {
  const all = [...Array.from({ length: 10 }, () => 900), ...Array.from({ length: 100 }, (_, index) => index + 1)];

  expect(summarize(all, 10, 3)).toEqual({ n: 100, dropped: 3, p50: 50, p95: 95, p99: 99, max: 100 });
});

const listeners: ((event: KeyboardEvent) => void)[] = [];

const stops: (() => void)[] = [];

afterEach(() => {
  listeners.splice(0).forEach((handler) => document.removeEventListener("keydown", handler));
  stops.splice(0).forEach((stop) => stop());
  document.querySelector(".switcher")?.remove();
  document.querySelector(".app-fake")?.remove();
});

const fakeSwitcher = (values: string[]) => {
  const keys: string[] = [];
  const picked: string[] = [];

  const close = () => document.querySelector(".switcher")?.remove();

  const handler = (event: KeyboardEvent) => {
    keys.push(event.code === "KeyF" && event.metaKey && !event.shiftKey ? "open" : event.key);

    if (event.code === "KeyF" && event.metaKey && !event.shiftKey) {
      document.body.insertAdjacentHTML("beforeend", `<div class="switcher"><input />${values.map((value) => `<div class="app-combobox-item" data-value="${value}"></div>`).join("")}</div>`);
      document.querySelector(".app-combobox-item")?.setAttribute("data-highlighted", "");
    } else if (event.key === "ArrowDown") {
      const list = [...document.querySelectorAll(".app-combobox-item")];
      const now = list.findIndex((item) => item.hasAttribute("data-highlighted"));

      list[now]?.removeAttribute("data-highlighted");
      list[(now + 1) % list.length]?.setAttribute("data-highlighted", "");
    } else if (event.key === "Enter") {
      picked.push(document.querySelector(".app-combobox-item[data-highlighted]")?.getAttribute("data-value") ?? "");
      close();
    } else if (event.key === "Escape") close();
  };

  document.addEventListener("keydown", handler);
  listeners.push(handler);

  return { keys, picked };
};

const deps = (probe: Parameters<typeof runSwitchWorkload>[0]["probe"]) => ({ probe, sleep: async () => {}, random: () => 0, until: async () => {}, terminalNames: ["t"] });

const counting = () => {
  let opens = 0;
  let switches = 0;

  return { samples: () => ({ open: Array.from({ length: opens }, () => 1), switch: Array.from({ length: switches }, () => 1) }), dropped: () => ({ open: 0, switch: 0 }), shown: () => false, selected: () => {}, log: () => Array.from({ length: switches }, (_, at) => ({ value: "", outcome: "sample" as const, parts: at % 2 ? { drawn: at } : { committed: at }, painter: null, context: null })), bump: (kind: "open" | "switch") => (kind === "open" ? (opens += 1) : (switches += 1)) };
};

it("sp4_the_loops_press_the_chord_then_escape_and_enter_onto_alternating_kinds", async () => {
  const fake = fakeSwitcher(["action:x", "agent:a1", "terminal:t1", "agent:a2", "terminal:t2"]);
  const counts = counting();

  const count = (event: KeyboardEvent) => {
    if (event.key === "Escape") counts.bump("open");

    if (event.key === "Enter") counts.bump("switch");
  };

  document.addEventListener("keydown", count);
  listeners.push(count);

  const report = await runSwitchWorkload(deps(counts));

  expect(fake.keys.slice(0, 2)).toEqual(["open", "Escape"]);
  expect(fake.picked.length).toBe(110);
  expect(fake.picked.slice(0, 4).map((value) => value.split(":")[0])).toEqual(["agent", "terminal", "agent", "terminal"]);
  expect(report.switcher_open).toMatchObject({ n: 100, dropped: 0 });
  expect(report.switch).toMatchObject({ n: 100, dropped: 0 });
  expect(report.switch_parts).toEqual({ agent: { committed: { n: 50, p50: 58, p95: 104 } }, terminal: { drawn: { n: 50, p50: 59, p95: 105 } } });
});

it("sp4_a_switch_step_never_looks_for_an_agents_own_terminal", () => {
  const agent = door("w", "idle", "idle");
  const terminals = [info("1", { program: "shell", owner: "w" }), info(agent.terminal_id ?? "", { program: "claude" }), info("3", { program: "zsh", owner: "w", running: false }), info("40", { program: "shell", owner: "w" })];

  expect(listedTerminalNames([agent], terminals)).toEqual(["shell", "shell"]);
});

it("sp4_a_failed_switch_loop_still_hands_over_the_opens_it_took", async () => {
  fakeSwitcher(["agent:a1"]);
  const counts = counting();
  const count = (event: KeyboardEvent) => { if (event.key === "Escape") counts.bump("open"); };

  const opened = vi.fn();

  document.addEventListener("keydown", count);
  listeners.push(count);

  await expect(runSwitchWorkload({ ...deps(counts), opened })).rejects.toThrow(/no terminal/);
  expect(opened).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ n: 100, dropped: 0 }));
});

it("sp4_a_project_without_a_terminal_fails_the_run_instead_of_shortening_it", async () => {
  fakeSwitcher(["agent:a1"]);

  await expect(runSwitchWorkload(deps(counting()))).rejects.toThrow(/no terminal/);
});

it("sp4_an_empty_series_names_itself_and_not_the_keystroke_error", () => {
  expect(() => summarize([1, 2], 10, 0, "switch")).toThrow("no switch sample");
  expect(() => summarize([], 0, 0, "open")).not.toThrow(/key was echoed/);
});

it("sp4_the_open_press_is_the_one_the_registry_binds_to_the_switcher", async () => {
  const { pressOf, CHORDS } = await import("../keys/chords");

  // SAFETY: pressOf reads only the modifier flags and code that openInit sets.
  expect(pressOf(openInit() as KeyboardEvent)).toBe(CHORDS["switcher.open"].presses[0]);
});

const isTerminal = (value: string) => value.startsWith("terminal:");

const appSwitcher = (rows: string[], unshown: string[] = []) => {
  const picked: string[] = [];
  let order = [...rows];
  const items = () => [...document.querySelectorAll(".switcher .app-combobox-item")];
  const bubble = (value: string) => `<section class="bubble" data-bubble="${value.slice(9)}" hidden><div data-terminal="${value.slice(9)}"></div></section>`;

  document.body.insertAdjacentHTML("beforeend", `<div class="app-fake"><div class="pane-screen"></div>${rows.map((value) => (isTerminal(value) ? bubble(value) : `<div role="treeitem" data-id="${value}" aria-selected="false"></div>`)).join("")}</div>`);

  const show = (value: string) => {
    const own = !unshown.includes(value);

    if (isTerminal(value)) {
      document.querySelectorAll(".bubble").forEach((section) => section.toggleAttribute("hidden", !own || section.getAttribute("data-bubble") !== value.slice(9)));

      return;
    }

    document.querySelectorAll("[role=treeitem]").forEach((item) => item.setAttribute("aria-selected", String(item.getAttribute("data-id") === value)));
    const terminal = document.createElement("div");

    terminal.setAttribute("data-terminal", `pane-${value}`);
    document.querySelector(".pane-screen")?.replaceChildren(...(own ? [terminal] : []));
  };

  const handler = (event: KeyboardEvent) => {
    if (event.code === "KeyF" && event.metaKey && !event.shiftKey) {
      document.body.insertAdjacentHTML("beforeend", `<div class="switcher"><input />${order.map((value) => `<div class="app-combobox-item" data-value="${value}"></div>`).join("")}</div>`);
      document.querySelector<HTMLInputElement>(".switcher input")?.focus();
      (items().find((item) => item.getAttribute("data-value") === picked.at(-1)) ?? items()[0])?.setAttribute("data-highlighted", "");
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const now = items().findIndex((item) => item.hasAttribute("data-highlighted"));
      const next = Math.min(items().length - 1, Math.max(0, now + (event.key === "ArrowDown" ? 1 : -1)));

      queueMicrotask(() => {
        items()[now]?.removeAttribute("data-highlighted");
        items()[next]?.setAttribute("data-highlighted", "");
      });
    } else if (event.key === "Enter") {
      const value = document.querySelector(".app-combobox-item[data-highlighted]")?.getAttribute("data-value") ?? "";
      const terminals = order.filter(isTerminal).reverse();

      picked.push(value);
      document.querySelector(".switcher")?.remove();
      show(value);
      order = order.map((row) => (isTerminal(row) ? (terminals.shift() ?? row) : row));
    } else if (event.key === "Escape") document.querySelector(".switcher")?.remove();
  };

  document.addEventListener("keydown", handler);
  listeners.push(handler);

  return { picked };
};

const until = (find: () => boolean, ms: number) => new Promise<void>((resolve) => {
  const end = Date.now() + ms;
  const tick = () => (find() || Date.now() > end ? resolve() : setTimeout(tick, 0));

  tick();
});

const realProbe = (started = true) => {
  const probe = createSwitchProbe(() => performance.now(), document, (ms, run) => window.setTimeout(run, Math.min(ms, 50)), (timer) => window.clearTimeout(timer));

  if (started) stops.push(probe.start());

  return { probe, sleep: async () => {}, random: () => 0, until, terminalNames: ["t"] };
};

it("sp11_every_step_is_marked", async () => {
  const fake = appSwitcher(["a1", "a2", "terminal:t1", "terminal:t2", "ws1", "ws2"], ["ws1", "ws2"]);
  const report = await runSwitchWorkload(realProbe());

  expect(report.switch_steps).toHaveLength(110);
  expect(fake.picked).toEqual(report.switch_steps.map((entry) => entry.value));
  expect(report.switch_steps.every((entry) => entry.outcome === "sample")).toBe(true);
  expect(report.switch).toMatchObject({ n: 100, dropped: 0 });

  await expect(runSwitchWorkload(realProbe(false))).rejects.toThrow(/step 1 onto a\d was never marked/);
});

it("sp11_dropped_step_is_named", async () => {
  appSwitcher(["a1", "a2", "terminal:t1", "terminal:t2"], ["terminal:t1"]);

  const report = await runSwitchWorkload(realProbe());

  expect(report.switch_steps.some((entry) => entry.value === "terminal:t1")).toBe(true);
  expect(report.switch_steps.every((entry) => entry.outcome === (entry.value === "terminal:t1" ? "dropped" : "sample"))).toBe(true);
  expect(report.switch.dropped).toBe(report.switch_steps.slice(10).filter((entry) => entry.outcome === "dropped").length);
});
