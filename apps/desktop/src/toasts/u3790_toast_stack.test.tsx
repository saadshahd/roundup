import { cleanup, fireEvent, screen, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import css from "../ui/Toast.css?raw";
import { agent, USER } from "../testing/nodes";
import { TOAST_AGENT as AGENT, alerts, by, mountToasts, status, toastTodo as todo } from "./toastFixture";

const tree = () => [agent("a", "working", "x", { name: "scout" }), agent("b", "working", "x", { name: "mason" }), agent("c", "working", "x", { name: "tiler" })];

const settle = async () => {
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
};


const actions = () => [...document.querySelectorAll<HTMLElement>(".app-toast-action")];

const region = () => screen.getByRole("region");

const cards = (view: { container: HTMLElement }) => [...view.container.querySelectorAll<HTMLElement>(".app-toast")];

const bar = (card: HTMLElement) => card.querySelector<HTMLElement>(".app-toast-bar")!;


const hover = (on: boolean) => fireEvent[on ? "pointerEnter" : "pointerLeave"](region());

/** The stack is fanned out into a list while hovered or focused, and folded into a pile otherwise. */
const fanned = (card: HTMLElement) => card.hasAttribute("data-expanded");

const index = (card: HTMLElement) => card.style.getPropertyValue("--toast-index");

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("u3790 every Toast has a time and shows it", () => {
  it("u3790_a_notice_hides_at_five_seconds", async () => {
    const { app, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    await vi.advanceTimersByTimeAsync(4900);
    expect(cards(view)).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(100);
    expect(cards(view)).toHaveLength(0);
  });

  it("u3790_a_failure_toast_hides_at_ten_seconds_or_on_dismissal", async () => {
    const { app, view } = await mountToasts(tree(), { unreadable: true });

    const fail = async () => {
      app.emit(by(AGENT, { name: "todo.updated", data: todo(7, USER) }));
      await settle();
      fireEvent.click(screen.getByRole("button", { name: /Changed Todo/ }));
      await settle();
    };

    await fail();
    await vi.advanceTimersByTimeAsync(9900);
    expect(alerts()).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(500);
    expect(alerts()).toHaveLength(0);

    await fail();
    expect(alerts()).toHaveLength(1);
    fireEvent.click(within(alerts()[0]!.closest<HTMLElement>(".app-toast")!).getByRole("button", { name: "Dismiss" }));
    await vi.advanceTimersByTimeAsync(400);
    expect(alerts()).toHaveLength(0);
    expect(view.container.querySelector(".app-toast")).toBeNull();
  });

  it("u3790_the_bar_drains_with_the_time_left", async () => {
    const { app, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    // The bar spans the whole time, so a paused timer and a paused bar stand at the same share.
    expect(bar(cards(view)[0]!).style.getPropertyValue("--toast-time")).toBe("5000ms");
    expect(bar(cards(view)[0]!).style.animationPlayState).toBe("running");
    expect(bar(cards(view)[0]!).getAttribute("aria-hidden")).toBe("true");
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("u3790_no_toast_outlives_its_time", async () => {
    const { app, view } = await mountToasts(tree(), { unreadable: true });

    app.emit(status("a", "needs-you"));
    await settle();
    await vi.advanceTimersByTimeAsync(10_000 + 400);
    await settle();
    expect(view.container.querySelector(".app-toast")).toBeNull();
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe("u3791 the time pauses and resumes", () => {
  const pausedAt = async (pause: () => void, resume: () => void) => {
    const { app, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    await vi.advanceTimersByTimeAsync(3000);
    pause();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(cards(view)).toHaveLength(1);
    expect(bar(cards(view)[0]!).style.animationPlayState).toBe("paused");
    resume();
    await vi.advanceTimersByTimeAsync(1900);
    expect(cards(view)).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(100);
    expect(cards(view)).toHaveLength(0);
  };

  it("u3791_hover_pauses_and_leaving_resumes_from_what_was_left", async () => {
    await pausedAt(() => hover(true), () => hover(false));
  });

  const runsOn = async (change: () => void) => {
    const { app, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    await vi.advanceTimersByTimeAsync(3000);
    change();
    await vi.advanceTimersByTimeAsync(1900);
    expect(cards(view)).toHaveLength(1);
    expect(bar(cards(view)[0]!).style.animationPlayState).toBe("running");
    await vi.advanceTimersByTimeAsync(100);
    expect(cards(view)).toHaveLength(0);
  };

  it("u3791_focus_in_the_stack_pauses_nothing", async () => {
    await runsOn(() => actions()[0]!.focus());
  });

  it("u3791_a_window_in_the_background_pauses_nothing", async () => {
    await runsOn(() => fireEvent(window, new Event("blur")));
    cleanup();

    const visibility = (value: "hidden" | "visible") => {
      Object.defineProperty(document, "visibilityState", { configurable: true, value });
      document.dispatchEvent(new Event("visibilitychange"));
      flush();
    };

    try {
      await runsOn(() => visibility("hidden"));
    } finally {
      Reflect.deleteProperty(document, "visibilityState");
    }
  });

  it("u3791_a_paused_toast_runs_no_timer_or_animation", async () => {
    const { app, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    hover(true);
    // The library's own announcement timers run out within 300 ms; the card's time must not be among the rest.
    await vi.advanceTimersByTimeAsync(300);
    expect(vi.getTimerCount()).toBe(0);
    expect(bar(cards(view)[0]!).style.animationPlayState).toBe("paused");
  });
});

describe("u3792 the cards stack and fan out", () => {
  const three = async () => {
    const mounted = await mountToasts(tree());

    for (const id of ["a", "b", "c"]) {
      mounted.app.emit(status(id, "needs-you"));
      await settle();
    }

    return mounted;
  };

  it("u3792_cards_behind_are_smaller_and_peek_out", async () => {
    const { view } = await three();
    const [front, middle, back] = cards(view);

    expect(front!.textContent).toContain("tiler");
    expect([front, middle, back].map((card) => index(card!))).toEqual(["0", "1", "2"]);
    expect(region().style.getPropertyValue("--toast-count")).toBe("3");
    expect([front, middle, back].some((card) => fanned(card!))).toBe(false);
  });

  it("u3792_hover_and_focus_fan_the_stack_into_a_list", async () => {
    const { view } = await three();

    hover(true);
    await settle();
    expect(cards(view).every(fanned)).toBe(true);
    expect(cards(view).map((card) => card.textContent?.trim())).toEqual(["tiler Needs you", "mason Needs you", "scout Needs you"]);
    hover(false);
    await settle();

    actions()[0]!.focus();
    await settle();
    expect(cards(view).every(fanned)).toBe(true);
  });

  it("u3792_leaving_folds_it_back", async () => {
    const { view } = await three();

    hover(true);
    await settle();
    hover(false);
    await settle();
    expect(cards(view).some(fanned)).toBe(false);
  });

  it("u3792_only_the_front_card_is_focusable_when_folded", async () => {
    await three();
    expect(actions().map((button) => button.tabIndex)).toEqual([0, -1, -1]);

    hover(true);
    await settle();
    expect(actions().map((button) => button.tabIndex)).toEqual([0, 0, 0]);
  });

  it("u3792_dismissing_a_card_closes_the_gap_without_folding", async () => {
    const { view } = await three();

    hover(true);
    await settle();
    fireEvent.keyDown(screen.getByRole("button", { name: "tiler: Needs you" }), { key: "Escape" });
    await vi.advanceTimersByTimeAsync(400);
    await settle();
    expect(cards(view).map(index)).toEqual(["0", "1"]);
    expect(cards(view).every(fanned)).toBe(true);
  });
});

describe("u3793 how the cards move", () => {
  it("u3793_a_new_toast_lifts_in_and_the_rest_move_back", async () => {
    const { app, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    app.emit(status("b", "needs-you"));
    await settle();

    const [front, behind] = cards(view);

    expect(front!.textContent).toContain("mason");
    expect(front!.hasAttribute("data-starting-style")).toBe(true);
    expect(index(behind!)).toBe("1");
    expect(behind!.hasAttribute("data-front")).toBe(false);
  });

  it("u3793_a_leaving_card_fades_and_sinks_while_the_rest_move_up", async () => {
    const { app, view } = await mountToasts(tree());

    app.emit(status("a", "needs-you"));
    await settle();
    app.emit(status("b", "needs-you"));
    await settle();
    const remaining = cards(view)[1]!.textContent;
    fireEvent.keyDown(screen.getByRole("button", { name: "mason: Needs you" }), { key: "Escape" });
    await vi.advanceTimersByTimeAsync(0);
    expect(cards(view)).toHaveLength(1);
    expect(cards(view)[0]!.textContent).toBe(remaining);
    expect(cards(view).map(index)).toEqual(["0"]);
  });

  it("u3793_only_transform_and_opacity_animate", () => {
    const properties = [...css.matchAll(/transition:\s*([^;]+);/g)].flatMap((match) => match[1]!.split(",").map((part) => part.trim().split(/\s+/)[0])).filter((name) => name !== "none");

    expect(properties.length).toBeGreaterThan(0);
    expect(new Set(properties)).toEqual(new Set(["translate", "scale", "opacity"]));
  });

  it("u3793_reduced_motion_switches_at_once_and_the_bar_still_drains", () => {
    const reduced = css.slice(css.indexOf("prefers-reduced-motion"));

    expect(reduced).toContain("transition: none");
    expect(reduced).not.toContain("animation");
    expect(css).toContain("animation: app-toast-drain");
  });
});
