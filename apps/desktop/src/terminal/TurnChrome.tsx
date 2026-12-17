import { For, Show } from "solid-js";
import { BusyButton } from "../ui/BusyButton";
import { createCopyFeedback } from "../ui/CopyButton";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";
import "./turnChrome.css";

type TurnStatus = "ok" | "error" | "running";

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

type TurnChromeProps = {
  sticky: () => StickyTurn | null;
  minimap: () => TurnMinimap | null;
  onToggleFold: (turnIndex: number) => void;
  onCopyOutput: (turnIndex: number) => Promise<void> | void;
  onJumpToTurn: (turnIndex: number) => void;
};

const statusOf = (turn: { exitCode: number | null; running: boolean }): TurnStatus =>
  turn.running ? "running" : turn.exitCode === 0 ? "ok" : "error";

const statusWord = (turn: { exitCode: number | null; running: boolean }): string | null => {
  if (turn.running) return copy.turnRunning;

  return turn.exitCode === null ? null : copy.turnExit(turn.exitCode);
};

const pct = (ratio: number): string => `${(Math.min(Math.max(ratio, 0), 1) * 100).toFixed(4)}%`;

const segmentName = (turn: MinimapTurn): string => copy.turnSegment(turn.commandPreview, turn.lineCount);

export const TurnChrome = (props: TurnChromeProps) => {
  const copyFeedback = createCopyFeedback();

  return (
    <div class="turn-chrome">
      <Show when={props.sticky()}>
        {(turn) => (
          <div class="turn-chrome-header" role="group" aria-label={copy.turnHeader} data-folded={turn().folded ? "true" : undefined}>
            <span class="turn-chrome-command">{turn().command ?? copy.turnCommandFallback}</span>
            <Show when={turn().cwd}>
              <span class="turn-chrome-cwd">{turn().cwd}</span>
            </Show>
            <Show when={statusWord(turn())}>
              <span class="turn-chrome-status" data-status={statusOf(turn())}>{statusWord(turn())}</span>
            </Show>
            <BusyButton
              kind="quiet"
              busyLabel={copy.copying}
              onClick={() => {
                const index = turn().turnIndex;
                const runCopy = props.onCopyOutput;

                return copyFeedback.run(async () => { await runCopy(index); }, () => {}, () => {});
              }}
            >
              {copyFeedback.copied() ? copy.copied : copy.turnCopyOutput}
            </BusyButton>
            <button
              type="button"
              data-button="quiet"
              onClick={() => props.onToggleFold(turn().turnIndex)}
            >
              {turn().folded ? copy.turnUnfold : copy.turnFold}
            </button>
          </div>
        )}
      </Show>
      <Show when={props.minimap()}>
        {(map) => (
          <nav class="turn-chrome-minimap" aria-label={copy.turnMinimap}>
            <div
              class="turn-chrome-minimap-thumb"
              aria-hidden="true"
              style={{ top: pct(map().viewportTopRatio), height: pct(map().viewportHeightRatio) }}
            />
            <For each={map().entries}>
              {(turn) => (
                <Tip kind="changing" text={segmentName(turn)}>
                  {trigger => (
                    <button
                      {...trigger({
                        onClick: () => props.onJumpToTurn(turn.turnIndex),
                      })}
                      type="button"
                      class="turn-chrome-minimap-turn"
                      data-status={statusOf(turn)}
                      data-folded={turn.folded ? "true" : undefined}
                      style={{ top: pct(turn.topRatio), height: pct(turn.heightRatio) }}
                      aria-label={segmentName(turn)}
                    />
                  )}
                </Tip>
              )}
            </For>
          </nav>
        )}
      </Show>
    </div>
  );
};
