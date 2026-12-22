import { createRoot, flush } from "solid-js";
import { createToastQueue } from "./queue";
import { cleanup, fireEvent, screen } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { agent, USER } from "../testing/nodes";
import { TOAST_AGENT as AGENT, by, mountToasts, pad, status, toastTodo as todo, UNREADABLE } from "./toastFixture";

const tree = () => [agent("a", "working", "x", { name: "scout" }), agent("b", "working", "x", { name: "mason" })];

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
};

const names = (cards: HTMLElement[]) => cards.map((card) => card.textContent?.trim());

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("u410 which events make a Toast", () => {
  it("u410_needs_you_makes_a_toast", async () => {
    const { app, toasts, sounds } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();

    expect(toasts()).toHaveLength(1);
    expect(names(toasts())).toEqual(["scout Needs you"]);
    expect(sounds).toHaveLength(1);
  });

  it("u410_error_makes_a_toast", async () => {
    const { app, toasts, sounds } = await mountToasts(tree());

    app.emit(status("b", "error"));
    await settle();

    expect(names(toasts())).toEqual(["mason"]);
    expect(sounds).toHaveLength(1);
  });

  it("u410_an_agent_editing_the_users_todo_makes_a_toast", async () => {
    const { app, toasts, sounds } = await mountToasts(tree(), { todos: [todo(7, USER, "ship it")] });

    app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER, "ship it") }));
    await settle();

    expect(names(toasts())).toEqual(['scout Changed Todo "ship it"']);
    expect(sounds).toHaveLength(1);
  });

  it("u410_other_changes_make_none", async () => {
    const { app, toasts, sounds } = await mountToasts(tree(), { todos: [todo(7, AGENT)], pads: [pad("plan", AGENT)] });

    for (const kind of ["done", "idle", "working", "blocked"] as const) app.emit(status("a", kind));

    app.emit(by(AGENT, { name: "todo.updated", data: todo(7, AGENT) }));
    app.emit(by(AGENT, { name: "pad.changed", data: { name: "plan" } }));
    app.emit(by(USER, { name: "pad.changed", data: { name: "plan" } }));
    app.emit(by(USER, { name: "todo.updated", data: todo(8, USER) }));
    await settle();

    expect(toasts()).toHaveLength(0);
    expect(sounds).toHaveLength(0);

    app.emit(status("a", "needs-you"));
    app.emit(status("a", "needs-you"));
    await settle();

    expect(toasts()).toHaveLength(1);
    expect(sounds).toHaveLength(1);
  });

  it("u410_loading_a_project_makes_none", async () => {
    const { app, toasts, sounds } = await mountToasts([agent("a", "needs-you", "x", { name: "scout" })]);

    app.emit(status("a", "needs-you"));
    await settle();

    expect(toasts()).toHaveLength(0);
    expect(sounds).toHaveLength(0);
  });
});

describe("u411 what a Toast shows and how it leaves", () => {
  it.each(["needs-you", "error", "extension"] as const)("u411_a_toast_shows_glyph_name_and_one_line: %s", async (kind) => {
    const { app, toasts } = await mountToasts(tree());

    const update = kind === "extension"
      ? by(USER, { name: "extension.problem", data: { extension: "Workspace tools", cause: "Command could not start" } })
      : status("a", kind);

    app.emit(update);
    await settle();

    const toast = toasts()[0]!;

    const name = update.name === "extension.problem" ? update.data.extension : "scout";
    const line = update.name === "extension.problem" ? update.data.cause : undefined;

    expect(screen.getByRole("button", { name: new RegExp(name) })).toBe(toast);

    if (line) expect(toast.textContent).toContain(line);

    expect(toast.tagName).toBe("BUTTON");
    expect(toast.querySelector(".glyph")?.getAttribute("aria-hidden")).toBe("true");
  });

  it("u411_the_library_region_is_the_only_announcer", async () => {
    const { app, toasts, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    await vi.advanceTimersByTimeAsync(300);

    expect(toasts()).toHaveLength(1);
    expect(view.container.querySelector("[aria-live], [role=status], [role=alert]")).toBeNull();
    expect([...document.querySelectorAll("[data-ui-sdk-announcer]")].flatMap((region) => region.textContent ? [region.textContent] : [])).toEqual(["scout. Needs you"]);
  });

  it("u411_it_hides_after_five_seconds", async () => {
    const { app, toasts } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    await vi.advanceTimersByTimeAsync(4900);

    expect(toasts()).toHaveLength(1);

    await vi.advanceTimersByTimeAsync(100 + 150);
    await settle();

    expect(toasts()).toHaveLength(0);
  });

  it("u411_nothing_of_it_stays", async () => {
    const { app, view, toasts } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    fireEvent.keyDown(toasts()[0]!, { key: "Escape" });
    await vi.advanceTimersByTimeAsync(200);
    await settle();

    expect(toasts()).toHaveLength(0);
    expect(view.container.textContent).not.toContain("scout");
  });

  it("u411_no_bell_or_list_exists", async () => {
    const { app, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    await vi.advanceTimersByTimeAsync(6000);

    expect(view.container.querySelector("[aria-label*=bell i], [aria-label*=notification i], ul, ol > *")).toBeNull();
    expect(screen.queryByText(/scout/, { ignore: "[data-ui-sdk-announcer]" })).toBeNull();
  });
});

describe("u412 clicking a Toast opens what it names", () => {
  it("u412_clicking_selects_the_agent", async () => {
    const { app, toasts, connected, shown } = await mountToasts(tree());

    app.emit(status("b", "error"));
    await settle();
    fireEvent.click(toasts()[0]!);
    await settle();

    expect(connected.rail.selected()).toBe("b");
    expect(shown).toEqual(["/p"]);
    await vi.advanceTimersByTimeAsync(200);
    await settle();
    expect(toasts()).toHaveLength(0);
  });

  it("u412_clicking_opens_the_todo_drawer", async () => {
    const { app, toasts, connected } = await mountToasts(tree(), { todos: [todo(7, USER)] });

    app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER) }));
    await settle();
    fireEvent.click(toasts()[0]!);
    await settle();

    expect(connected.drawer.content()).not.toBeNull();
    expect(await screen.findByRole("checkbox")).toBeTruthy();


  });

  it("u6249c_gone_target_closes_without_a_failure", async () => {
    const { app, toasts, connected, view } = await mountToasts(tree(), { todos: [], pads: [] });

    app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER) }));
    await settle();
    fireEvent.click(toasts()[0]!);
    await settle();

    expect(connected.drawer.content()).toBeNull();
    expect(view.container.querySelector("[role=alert]")).toBeNull();
  });

  it("u412_a_refused_open_shows_the_failure_line", async () => {
    const { app, toasts, connected, view } = await mountToasts(tree(), { unreadable: true });

    app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER) }));
    await settle();
    fireEvent.click(toasts()[0]!);
    await settle();

    expect(connected.drawer.content()).toBeNull();
    expect(view.container.querySelector("[role=alert]")?.textContent).toContain(UNREADABLE);

    await vi.advanceTimersByTimeAsync(5000);
    expect(view.container.querySelector("[role=alert]")?.textContent).toContain(UNREADABLE);
  });
});

describe("u413 when roundup is not in front, and for the selected Agent", () => {
  it("u413_away_plays_the_sound_and_holds_the_toast", async () => {
    const { app, toasts, sounds, leaveWindow } = await mountToasts(tree());

    leaveWindow();
    app.emit(status("a", "needs-you"));
    await settle();

    expect(sounds).toHaveLength(1);
    expect(toasts()).toHaveLength(0);
  });

  it("u413_coming_back_shows_without_a_second_sound", async () => {
    const { app, toasts, sounds, leaveWindow, comeBack } = await mountToasts(tree());

    leaveWindow();
    app.emit(status("a", "needs-you"));
    app.emit(status("b", "error"));
    await settle();
    await vi.advanceTimersByTimeAsync(10_000);
    comeBack();
    await settle();

    expect(names(toasts())).toEqual(["mason", "scout Needs you"]);
    expect(sounds).toHaveLength(1);

    await vi.advanceTimersByTimeAsync(6000);
    await settle();
    expect(toasts()).toHaveLength(0);
  });

  it.each(["focus", "visibilitychange"])("z3788c_owner_cleanup_prevents_duplicate_work: %s", (event) => {
    const mount = () => {
      const front = vi.fn(() => false);
      const sound = vi.fn();
      const { queue, dispose } = createRoot(dispose => ({ queue: createToastQueue(front, sound), dispose }));

      queue.push({ key: "b", item: "agent:b", kind: "error", name: "mason", line: "Failed", selected: false, open: () => null });
      flush();
      front.mockReturnValue(true).mockClear();

      return { front, sound, queue, dispose };
    };

    const previous = mount();

    previous.dispose();

    const current = mount();

    try {
      fireEvent(event === "focus" ? window : document, new Event(event));
      flush();

      expect(previous.front).not.toHaveBeenCalled();
      expect(current.queue.shown()).toBe(1);
      expect(current.sound).toHaveBeenCalledTimes(1);
      current.front.mockClear();
      fireEvent(event === "focus" ? window : document, new Event(event));
      expect(current.front).not.toHaveBeenCalled();
    } finally { current.dispose(); }
  });

  it("u468_a_visible_child_prompt_has_no_duplicate_toast", async () => {
    const { app, toasts, sounds } = await mountToasts(tree(), { selected: "a" });

    app.emit(status("a", "needs-you"));
    await settle();

    expect(toasts()).toHaveLength(0);
    expect(sounds).toHaveLength(0);

    app.emit(status("b", "needs-you"));
    await settle();

    expect(toasts()).toHaveLength(1);
  });
});

describe("u414 few Toasts, never in the way, quiet when idle", () => {
  const many = () => Array.from({ length: 10 }, (_, index) => agent(`n${index}`, "working", "x", { name: `agent ${index}` }));

  it("u414_ten_events_make_at_most_three_toasts", async () => {
    const { app, toasts } = await mountToasts(many());

    for (let index = 0; index < 10; index += 1) app.emit(status(`n${index}`, "needs-you"));
    await settle();

    expect(names(toasts())).toEqual(["agent 9 Needs you", "agent 8 Needs you", "And 8 more"]);
  });

  it("u414_repeats_replace_and_one_sound_per_agent_per_five_seconds", async () => {
    const { app, toasts, sounds } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    app.emit(status("a", "error"));
    app.emit(status("a", "needs-you"));
    await settle();

    expect(toasts()).toHaveLength(1);
    expect(sounds).toHaveLength(1);

    await vi.advanceTimersByTimeAsync(5000);
    app.emit(status("a", "error"));
    await settle();

    expect(sounds).toHaveLength(2);
  });

  it("u414_idle_runs_nothing", async () => {
    const { toasts, app } = await mountToasts(tree());

    app.emit(status("a", "working"));
    await settle();

    expect(toasts()).toHaveLength(0);
    expect(vi.getTimerCount()).toBe(0);
  });
});
