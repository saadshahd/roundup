import { cleanup, fireEvent, render, screen, within } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { TurnChrome } from "./TurnChrome";
import type { MinimapTurn, StickyTurn, TurnMinimap } from "./TurnChrome";
import { copy } from "./copy";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const COMMAND = "cargo test --release -p gpu-terminal-engine";

const CWD = "/Users/saad.shahd/repos/roundup";

const sticky = (overrides: Partial<StickyTurn> = {}): StickyTurn => ({
  turnIndex: 3,
  command: COMMAND,
  cwd: CWD,
  exitCode: 0,
  running: false,
  outputLines: 200,
  folded: false,
  ...overrides,
});

const segment = (overrides: Partial<MinimapTurn> = {}): MinimapTurn => ({
  turnIndex: 1,
  topRatio: 0.1,
  heightRatio: 0.2,
  exitCode: 0,
  running: false,
  folded: false,
  commandPreview: "cargo test --release",
  lineCount: 200,
  ...overrides,
});

const minimap = (entries: MinimapTurn[], overrides: Partial<TurnMinimap> = {}): TurnMinimap => ({
  viewportTopRatio: 0.25,
  viewportHeightRatio: 0.5,
  entries,
  ...overrides,
});

const segmentName = (turn: MinimapTurn): string => copy.turnSegment(turn.commandPreview, turn.lineCount);

it("gt18_the_sticky_header_offers_the_turns_actions", () => {
  render(() => <TurnChrome sticky={() => sticky()} minimap={() => null} onToggleFold={() => {}} onCopyOutput={() => {}} onJumpToTurn={() => {}} />);

  const header = screen.getByRole("group", { name: copy.turnHeader });
  screen.getByText(COMMAND);
  screen.getByText(CWD);
  screen.getByText(copy.turnExit(0));
  expect(screen.getByText(copy.turnExit(0)).getAttribute("data-status")).toBe("ok");
  expect(header.getAttribute("aria-label")).toBe(copy.turnHeader);
  screen.getByRole("button", { name: copy.turnCopyOutput });
  screen.getByRole("button", { name: copy.turnFold });
});

it("gt18_the_sticky_header_is_absent_while_the_viewport_sits_at_a_turn_prompt", () => {
  render(() => <TurnChrome sticky={() => null} minimap={() => null} onToggleFold={() => {}} onCopyOutput={() => {}} onJumpToTurn={() => {}} />);

  expect(screen.queryByRole("group")).toBeNull();
});

it("gt18_copy_output_hands_off_once_and_reports_the_copy", async () => {
  vi.useFakeTimers();
  const onCopyOutput = vi.fn();
  render(() => <TurnChrome sticky={() => sticky()} minimap={() => null} onToggleFold={() => {}} onCopyOutput={onCopyOutput} onJumpToTurn={() => {}} />);

  fireEvent.click(screen.getByRole("button", { name: copy.turnCopyOutput }));
  await vi.advanceTimersByTimeAsync(0);
  flush();
  expect(onCopyOutput).toHaveBeenCalledTimes(1);
  expect(onCopyOutput).toHaveBeenCalledWith(3);
  screen.getByRole("button", { name: copy.copied });

  await vi.advanceTimersByTimeAsync(2000);
  flush();
  screen.getByRole("button", { name: copy.turnCopyOutput });
  expect(onCopyOutput).toHaveBeenCalledTimes(1);
});

it("gt18_fold_and_expand_ask_the_engine_once_per_click", () => {
  const onToggleFold = vi.fn();
  const [turn, setTurn] = createSignal(sticky());
  render(() => <TurnChrome sticky={turn} minimap={() => null} onToggleFold={onToggleFold} onCopyOutput={() => {}} onJumpToTurn={() => {}} />);

  const foldButton = screen.getByRole("button", { name: copy.turnFold });
  expect(foldButton.getAttribute("aria-pressed")).toBeNull();
  fireEvent.click(foldButton);
  expect(onToggleFold).toHaveBeenCalledTimes(1);
  expect(onToggleFold).toHaveBeenCalledWith(3);

  setTurn(sticky({ folded: true }));
  flush();
  const unfoldButton = screen.getByRole("button", { name: copy.turnUnfold });
  expect(unfoldButton.getAttribute("aria-pressed")).toBeNull();
  fireEvent.click(unfoldButton);
  expect(onToggleFold).toHaveBeenCalledTimes(2);
});

it("gt18_a_running_turn_names_running_and_not_an_exit", () => {
  const [turn, setTurn] = createSignal(sticky({ running: true, exitCode: null }));
  render(() => <TurnChrome sticky={turn} minimap={() => null} onToggleFold={() => {}} onCopyOutput={() => {}} onJumpToTurn={() => {}} />);

  expect(screen.getByText(copy.turnRunning).getAttribute("data-status")).toBe("running");
  expect(screen.queryByText(/exit/)).toBeNull();

  setTurn(sticky({ running: false, exitCode: 1 }));
  flush();
  expect(screen.getByText(copy.turnExit(1)).getAttribute("data-status")).toBe("error");
});

it("gt18_minimap_segments_are_buttons_that_jump_to_their_turn", () => {
  const onJumpToTurn = vi.fn();
  const firstTurn = segment();
  const secondTurn = segment({ turnIndex: 2, topRatio: 0.4, heightRatio: 0.1, commandPreview: "git status --short", lineCount: 3 });
  render(() => <TurnChrome sticky={() => null} minimap={() => minimap([firstTurn, secondTurn])} onToggleFold={() => {}} onCopyOutput={() => {}} onJumpToTurn={onJumpToTurn} />);

  const nav = screen.getByRole("navigation", { name: copy.turnMinimap });
  const first = within(nav).getByRole("button", { name: segmentName(firstTurn) });
  const second = within(nav).getByRole("button", { name: segmentName(secondTurn) });
  expect(first.tagName).toBe("BUTTON");
  expect(second.tagName).toBe("BUTTON");

  fireEvent.click(first);
  expect(onJumpToTurn).toHaveBeenCalledTimes(1);
  expect(onJumpToTurn).toHaveBeenCalledWith(1);
});

it("gt18_hovering_a_minimap_segment_names_its_command_and_line_count", async () => {
  vi.useFakeTimers();
  const shown = segment();
  const hoveredTurn = segment({ turnIndex: 2, topRatio: 0.4, commandPreview: "git status --short", lineCount: 3 });
  render(() => <TurnChrome sticky={() => null} minimap={() => minimap([shown, hoveredTurn])} onToggleFold={() => {}} onCopyOutput={() => {}} onJumpToTurn={() => {}} />);

  expect(screen.queryByRole("tooltip")).toBeNull();

  const hovered = screen.getByRole("button", { name: segmentName(hoveredTurn) });
  vi.spyOn(hovered, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 100, 16, 16));
  fireEvent.pointerEnter(hovered, { pointerType: "mouse", clientX: 108, clientY: 108 });
  await vi.advanceTimersByTimeAsync(200);
  flush();
  expect(screen.getByRole("tooltip").textContent).toBe(segmentName(hoveredTurn));

  fireEvent.pointerLeave(hovered, { pointerType: "mouse", clientX: 400, clientY: 400 });
  await vi.advanceTimersByTimeAsync(500);
  flush();
  expect(screen.queryByRole("tooltip")).toBeNull();
});

it("gt18_focusing_a_minimap_segment_shows_the_same_tip_as_hovering", async () => {
  const only = segment();
  render(() => <TurnChrome sticky={() => null} minimap={() => minimap([only])} onToggleFold={() => {}} onCopyOutput={() => {}} onJumpToTurn={() => {}} />);

  const trigger = screen.getByRole("button", { name: segmentName(only) });
  fireEvent.keyDown(document, { key: "Tab" });
  trigger.focus();
  const tip = await screen.findByRole("tooltip");
  expect(tip.textContent).toBe(segmentName(only));
});
