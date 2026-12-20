import { afterEach, expect, it } from "vitest";
import { openInit, runSwitchWorkload, summarize } from "./switch_run";

it("sp4_summary_discards_the_warm_up_and_ranks_by_nearest_rank", () => {
  const all = [...Array.from({ length: 10 }, () => 900), ...Array.from({ length: 100 }, (_, index) => index + 1)];

  expect(summarize(all, 10, 3)).toEqual({ n: 100, dropped: 3, p50: 50, p95: 95, p99: 99, max: 100 });
});

const listeners: ((event: KeyboardEvent) => void)[] = [];

afterEach(() => {
  listeners.splice(0).forEach((handler) => document.removeEventListener("keydown", handler));
  document.querySelector(".switcher")?.remove();
});

const fakeSwitcher = (values: string[], app = false) => {
  const keys: string[] = [];
  const picked: string[] = [];

  const close = () => document.querySelector(".switcher")?.remove();

  const handler = (event: KeyboardEvent) => {
    keys.push(event.code === "KeyP" && event.metaKey && event.shiftKey ? "open" : event.key);

    if (event.code === "KeyP" && event.metaKey && event.shiftKey) {
      document.body.insertAdjacentHTML("beforeend", `<div class="switcher"><input />${values.map((value) => `<div class="app-combobox-item" data-value="${value}"></div>`).join("")}</div>`);
      const last = app ? document.querySelector(`.app-combobox-item[data-value="${picked.at(-1)}"]`) : null;

      (last ?? document.querySelector(".app-combobox-item"))?.setAttribute("data-highlighted", "");
    } else if (event.key === "ArrowDown" || (app && event.key === "ArrowUp")) {
      const list = [...document.querySelectorAll(".app-combobox-item")];
      const now = list.findIndex((item) => item.hasAttribute("data-highlighted"));
      const next = !app ? (now + 1) % list.length : Math.min(list.length - 1, Math.max(0, now + (event.key === "ArrowDown" ? 1 : -1)));

      const move = () => {
        list[now]?.removeAttribute("data-highlighted");
        list[next]?.setAttribute("data-highlighted", "");
      };

      if (app) queueMicrotask(move);
      else move();
    } else if (event.key === "Enter") {
      picked.push(document.querySelector(".app-combobox-item[data-highlighted]")?.getAttribute("data-value") ?? "");
      close();
    } else if (event.key === "Escape") close();
  };

  document.addEventListener("keydown", handler);
  listeners.push(handler);

  return { keys, picked };
};

const deps = (probe: Parameters<typeof runSwitchWorkload>[0]["probe"]) => ({ probe, sleep: async () => {}, random: () => 0, until: async () => {} });

const settling = (probe: Parameters<typeof runSwitchWorkload>[0]["probe"]) => ({
  ...deps(probe),
  until: async (find: () => boolean) => {
    for (let tick = 0; tick < 50 && !find(); tick += 1) await Promise.resolve();
  },
});

const counting = () => {
  let opens = 0;
  let switches = 0;

  return { samples: () => ({ open: Array.from({ length: opens }, () => 1), switch: Array.from({ length: switches }, () => 1) }), dropped: () => ({ open: 0, switch: 0 }), shown: () => false, log: () => Array.from({ length: switches }, () => ({ value: "", outcome: "sample" as const })), bump: (kind: "open" | "switch") => (kind === "open" ? (opens += 1) : (switches += 1)) };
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

const logging = (shown: (value: string) => boolean, settle: "sample" | "dropped" | "none") => {
  const log: { value: string; outcome: "pending" | "sample" | "dropped" }[] = [];
  const base = counting();

  const handler = (event: KeyboardEvent) => {
    if (event.key === "Escape") base.bump("open");

    if (event.key !== "Enter") return;

    base.bump("switch");

    const value = document.querySelector(".app-combobox-item[data-highlighted]")?.getAttribute("data-value") ?? "";

    if (settle !== "none" && !value.startsWith("action:")) log.push({ value, outcome: settle });
  };

  document.addEventListener("keydown", handler);
  listeners.push(handler);

  return { ...base, shown, log: () => log.map((entry) => ({ ...entry })) };
};

it("sp11_every_step_is_marked", async () => {
  const fake = fakeSwitcher(["agent:a1", "terminal:t1", "agent:a2", "agent:a3", "terminal:t2"], true);

  const shownNow = (value: string) => value === "agent:a1";
  const report = await runSwitchWorkload(settling(logging(shownNow, "sample")));

  expect(report.switch_steps).toHaveLength(110);
  expect(fake.picked).toEqual(report.switch_steps.map((entry) => entry.value));
  expect(report.switch_steps.every((entry) => entry.outcome === "sample")).toBe(true);
  expect(report.switch_steps.some((entry) => entry.value === "agent:a1")).toBe(false);

  await expect(runSwitchWorkload(deps(logging(() => false, "none")))).rejects.toThrow(/step 1 onto agent:.* never marked/);
});

it("sp11_dropped_step_is_named", async () => {
  fakeSwitcher(["agent:a1", "terminal:t1", "agent:a2", "terminal:t2"]);

  const report = await runSwitchWorkload(deps(logging(() => false, "dropped")));

  expect(report.switch_steps[1]).toEqual({ step: 2, value: "terminal:t1", outcome: "dropped" });
});
