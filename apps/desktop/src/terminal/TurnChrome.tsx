import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import { debounce } from "@solid-primitives/scheduled";
import { durationMs } from "../ui/reorderMotion";
import "./turnChrome.css";

/**
 * The semantic-turn chrome a GPU Terminal pane floats over its viewport: the sticky prompt
 * header of the turn scrolled under the top edge (W3), and the clickable turn minimap on
 * the right edge (W3). The pane owns placement; this component owns nothing but its own
 * two surfaces, and every action it offers is a callback the pane wires to the engine.
 */

export type TurnStatus = "ok" | "error" | "running";

/** The turn whose prompt scrolled above viewport row 0, as the engine reports it. */
export type StickyTurn = {
  turnIndex: number;
  command: string | null;
  cwd: string | null;
  exitCode: number | null;
  running: boolean;
  outputLines: number;
  folded: boolean;
};

/** One proportional segment of the turn minimap. */
export type MinimapTurn = {
  turnIndex: number;
  topRatio: number;
  heightRatio: number;
  exitCode: number | null;
  running: boolean;
  folded: boolean;
  commandPreview: string;
  lineCount: number;
};

/** Minimap geometry: where the viewport sits and where every turn sits. */
export type TurnMinimap = {
  viewportTopRatio: number;
  viewportHeightRatio: number;
  entries: MinimapTurn[];
};

export type TurnChromeProps = {
  /** The turn under the viewport's top row, or null while none qualifies. */
  sticky: () => StickyTurn | null;
  /** Minimap geometry, or null while the pane is not showing the minimap. */
  minimap: () => TurnMinimap | null;
  /** Fold or expand the turn; the pane returns the engine's new folded state. */
  onToggleFold: (turnIndex: number) => void;
  /** Copy the turn's exact unwrapped output; resolves once the text is handed off. */
  onCopyOutput: (turnIndex: number) => Promise<void> | void;
  /** Scroll the viewport straight to the turn's tracked prompt row. */
  onJumpToTurn: (turnIndex: number) => void;
};

const statusOf = (turn: { exitCode: number | null; running: boolean }): TurnStatus =>
  turn.running ? "running" : turn.exitCode === 0 ? "ok" : "error";

const statusWord = (turn: { exitCode: number | null; running: boolean }): string | null => {
  if (turn.running) return "running";

  return turn.exitCode === null ? null : `exit ${turn.exitCode}`;
};

const pct = (ratio: number): string => `${(Math.min(Math.max(ratio, 0), 1) * 100).toFixed(4)}%`;

const segmentName = (turn: MinimapTurn): string => `${turn.commandPreview} · ${turn.lineCount} lines`;

export const TurnChrome = (props: TurnChromeProps) => {
  const [hovered, setHovered] = createSignal<number | null>(null, { ownedWrite: true });
  const [copied, setCopied] = createSignal(false, { ownedWrite: true });
  let clearCopied = () => {};

  onCleanup(() => clearCopied());

  const hoveredTurn = createMemo(() =>
    props.minimap()?.entries.find(turn => turn.turnIndex === hovered()) ?? null,
  );

  const copyOutput = async (turnIndex: number) => {
    clearCopied();
    await props.onCopyOutput(turnIndex);
    setCopied(true);
    const clear = debounce(() => { setCopied(false); }, durationMs("--duration-copy"));
    clearCopied = clear.clear;
    clear();
  };

  return (
    <div class="turn-chrome">
      <Show when={props.sticky()}>
        {(turn) => (
          <div class="turn-chrome-header" role="group" aria-label="Turn command header" data-folded={turn().folded ? "true" : undefined}>
            <span class="turn-chrome-command">{turn().command ?? "command"}</span>
            <Show when={turn().cwd}>
              <span class="turn-chrome-cwd">{turn().cwd}</span>
            </Show>
            <Show when={statusWord(turn())}>
              <span class="turn-chrome-status" data-status={statusOf(turn())}>{statusWord(turn())}</span>
            </Show>
            <button
              type="button"
              class="turn-chrome-button"
              onClick={() => { void copyOutput(turn().turnIndex); }}
            >
              {copied() ? "Copied" : "Copy output"}
            </button>
            <button
              type="button"
              class="turn-chrome-button"
              aria-pressed={turn().folded ? "true" : "false"}
              onClick={() => props.onToggleFold(turn().turnIndex)}
            >
              {turn().folded ? "Expand" : "Fold"}
            </button>
          </div>
        )}
      </Show>
      <Show when={props.minimap()}>
        {(map) => (
          <nav class="turn-chrome-minimap" aria-label="Turn minimap">
            <div
              class="turn-chrome-minimap-thumb"
              aria-hidden="true"
              style={{ top: pct(map().viewportTopRatio), height: pct(map().viewportHeightRatio) }}
            />
            <For each={map().entries}>
              {(turn) => (
                <button
                  type="button"
                  class="turn-chrome-minimap-turn"
                  data-status={statusOf(turn)}
                  data-folded={turn.folded ? "true" : undefined}
                  style={{ top: pct(turn.topRatio), height: pct(turn.heightRatio) }}
                  aria-label={segmentName(turn)}
                  onMouseEnter={() => setHovered(turn.turnIndex)}
                  onMouseLeave={() => setHovered(null)}
                  onFocus={() => setHovered(turn.turnIndex)}
                  onBlur={() => setHovered(null)}
                  onClick={() => props.onJumpToTurn(turn.turnIndex)}
                />
              )}
            </For>
            <Show when={hoveredTurn()}>
              {(turn) => (
                <div class="turn-chrome-minimap-tip" role="tooltip" style={{ top: pct(turn().topRatio) }}>
                  {segmentName(turn())}
                </div>
              )}
            </Show>
          </nav>
        )}
      </Show>
    </div>
  );
};
