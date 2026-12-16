import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import { debounce } from "@solid-primitives/scheduled";
import { durationMs } from "../ui/reorderMotion";
import "./turnChrome.css";


export type TurnStatus = "ok" | "error" | "running";

export type StickyTurn = {
  turnIndex: number;
  command: string | null;
  cwd: string | null;
  exitCode: number | null;
  running: boolean;
  outputLines: number;
  folded: boolean;
};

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

export type TurnMinimap = {
  viewportTopRatio: number;
  viewportHeightRatio: number;
  entries: MinimapTurn[];
};

export type TurnChromeProps = {
  sticky: () => StickyTurn | null;
  minimap: () => TurnMinimap | null;
  onToggleFold: (turnIndex: number) => void;
  onCopyOutput: (turnIndex: number) => Promise<void> | void;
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
