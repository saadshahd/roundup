import { createSignal, flush } from "solid-js";
import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Kind } from "@contracts/Kind";
import { ReducedMotionContext } from "../app/reducedMotion";
import { KindGlyph } from "./KindGlyph";

const markOf = (kind: Kind) => {
  const { container } = render(() => <KindGlyph kind={kind} />);

  return container.querySelector("span");
};

afterEach(cleanup);

describe("u401 ring-fill", () => {
  const kinds: Kind[] = ["error", "needs-you", "blocked", "working", "idle", "done"];

  it("u401_tones_and_ink_hold", () => {
    const inked = kinds.filter((kind) => markOf(kind)?.classList.contains("ink"));
    const tones = kinds.map((kind) => markOf(kind)?.dataset["tone"]);

    expect(inked).toEqual(["error", "needs-you"]);
    expect(tones).toEqual(["red", "amber", "grey", "accent", "grey", "grey"]);
  });

  it("u401_the_box_aria_and_stillness_hold", () => {
    const { container } = render(() => <KindGlyph kind="working" />);
    const span = container.querySelector("span");

    expect([span?.getAttribute("role"), span?.getAttribute("aria-label")]).toEqual(["img", "Working"]);
    expect(container.querySelector("svg")?.querySelector("animate, animateTransform")).toBeNull();
  });
});

describe("u3010c_m9", () => {
  it("u3010c_a_kind_change_keeps_one_accessible_glyph_and_drops_the_old_mark", async () => {
    const [kind, setKind] = createSignal<Kind>("idle");
    const { container } = render(() => <ReducedMotionContext value={() => false}><KindGlyph kind={kind()} /></ReducedMotionContext>);

    setKind("working");
    flush();
    expect(container.querySelectorAll("[role=img]")).toHaveLength(1);
    expect(container.querySelector("span")?.dataset["drawing"]).toBe("quarter");
  });

  it("u3010c_a_second_change_mid_fade_leaves_one_mark_of_the_latest_kind", async () => {
    document.documentElement.style.setProperty("--duration-reduced", "150ms");
    const [kind, setKind] = createSignal<Kind>("idle");
    const { container } = render(() => <ReducedMotionContext value={() => false}><KindGlyph kind={kind()} /></ReducedMotionContext>);

    setKind("working");
    await waitFor(() => expect(container.querySelectorAll("svg")).toHaveLength(2));
    setKind("error");
    await waitFor(() => expect(container.querySelectorAll("svg")).toHaveLength(1));
    expect([container.querySelectorAll("svg").length, container.querySelector("span")?.dataset["drawing"]]).toEqual([1, "cross"]);
  });
});

describe("u3010c_m9_first_change", () => {
  it("u3010c_the_first_change_after_mount_mounts_a_leaving_mark_that_clears", async () => {
    document.documentElement.style.setProperty("--duration-reduced", "150ms");
    const [kind, setKind] = createSignal<Kind>("error");
    const { container } = render(() => <ReducedMotionContext value={() => false}><KindGlyph kind={kind()} /></ReducedMotionContext>);

    setKind("idle");
    await Promise.resolve();
    expect(container.querySelectorAll("svg").length).toBe(2);
    await waitFor(() => expect(container.querySelectorAll("svg")).toHaveLength(1));
  });
});


it("u3010c_reduced_motion_settles_a_kind_change_and_an_in_progress_fade_immediately", async () => {
  document.documentElement.style.setProperty("--duration-reduced", "150ms");
  const [kind, setKind] = createSignal<Kind>("idle");
  const [reduced, setReduced] = createSignal(false);
  const { container } = render(() => <ReducedMotionContext value={reduced}><KindGlyph kind={kind()} /></ReducedMotionContext>);

  setKind("error");
  await waitFor(() => expect(container.querySelectorAll("svg")).toHaveLength(2));
  setReduced(true);
  flush();
  expect(container.querySelectorAll("svg")).toHaveLength(1);
  setKind("working");
  flush();
  expect(container.querySelectorAll("svg")).toHaveLength(1);
  expect(container.querySelector('[role="img"]')?.getAttribute("aria-label")).toBe("Working");
});

it("u3800d_a_redraw_that_keeps_the_kind_starts_no_fade", () => {
  document.documentElement.style.setProperty("--duration-reduced", "150ms");
  const [row, redraw] = createSignal<{ kind: Kind }>({ kind: "working" }, { equals: false });
  const { container } = render(() => <ReducedMotionContext value={() => false}><KindGlyph kind={row().kind} /></ReducedMotionContext>);

  redraw({ kind: "working" });
  flush();
  expect(container.querySelectorAll("svg")).toHaveLength(1);
});

it("u3010a_the_working_arc_turns_the_glyphs_svg_never_a_node_inside_it", () => {
  const turned: string[] = [];

  document.documentElement.style.setProperty("--duration-working", "960ms");
  document.documentElement.style.setProperty("--easing-working", "cubic-bezier(0, 0, 1, 1)");
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  Object.defineProperty(Element.prototype, "animate", {
    configurable: true,
    value(this: Element, keyframes: PropertyIndexedKeyframes) {
      if (keyframes.transform) turned.push(this.tagName);

      return { finished: Promise.resolve(), cancel() {}, finish() {}, addEventListener() {}, removeEventListener() {} };
    },
  });
  render(() => <ReducedMotionContext value={() => false}><KindGlyph kind="working" /></ReducedMotionContext>);

  // An SVG child repaints and relays out its page every frame; the `<svg>` box turns on the compositor.
  expect(turned).toEqual(["svg"]);
  Reflect.deleteProperty(Element.prototype, "animate");
  vi.unstubAllGlobals();
});
