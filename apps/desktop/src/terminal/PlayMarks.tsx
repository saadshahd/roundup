import { plainFailure } from "../app/refusalCopy";
import { viewOpening } from "../state/viewHold";
import { createMemo, createSignal, For, onCleanup, onSettled, Show, untrack } from "solid-js";
import { makeEventListener } from "@solid-primitives/event-listener";
import { createMessageToast } from "../ink/messageToast";
import { PlayMark } from "../ui/PlayMark";
import type { ConnectedProject } from "../state/connectedProject";
import type { RailNode } from "@contracts/agent/RailNode";
import { doorTerminalId } from "../state/doorNode";
import type { Screens } from "./screens";
import type { Emulator } from "./emulator";
import type { PlayLine } from "./playLines";
import { railAge } from "../shelf/Age";
import { useDisplayNow } from "../state/clock";
import { copy } from "./copy";
import { ENGINE_PADDING_X_CSS, ENGINE_PADDING_Y_CSS } from "./nativeSurfaceGeometry";

const sameLines = (a: readonly PlayLine[], b: readonly PlayLine[]): boolean =>
  a.length === b.length && a.every((line, at) => line.row === b[at]?.row && line.column === b[at]?.column && line.span === b[at]?.span && line.command === b[at]?.command);

const rowsOrigin = (host: HTMLElement) => {
  const gpuSurface = host.querySelector<HTMLElement>(".gpu-terminal-surface");

  if (gpuSurface) return { element: gpuSurface, padTop: ENGINE_PADDING_Y_CSS / 2, padLeft: ENGINE_PADDING_X_CSS / 2 };

  return { element: host.querySelector<HTMLElement>(".xterm-screen") ?? host, padTop: 0, padLeft: 0 };
};

/**
 * U7889: a ▶ at the start of each screen line of an Agent's Terminal that equals a shell command the Agent printed (U7889a); it shows
 * while the pointer is over the line or the button has focus. A click runs the command in a shell the Agent owns (U7889b, c)
 * and shows that shell's Bubble (U7889d). Nothing is typed into the Agent's own Terminal.
 */
export const PlayMarks = (props: { connected: ConnectedProject; agent: string; emulator: Emulator; host: HTMLElement; cell: () => { height: number; width: number } }) => {
  // The parent keys this component by Agent and Terminal, so these props never change while it lives.
  const { connected, agent, emulator, host } = untrack(() => props);
  const { app, rail, events } = connected;
  const [printed, setPrinted] = createSignal<readonly string[]>([]);
  const [lines, setLines] = createSignal<PlayLine[]>([], { equals: sameLines });
  const [hover, setHover] = createSignal<number | null>(null, { ownedWrite: true });
  const [origin, setOrigin] = createSignal(rowsOrigin(host), { ownedWrite: true, equals: (a, b) => a.element === b.element });
  const [readAt, setReadAt] = createSignal<number | undefined>();
  const now = useDisplayNow(() => readAt() !== undefined);

  const age = (): string | undefined => {
    const at = readAt();

    return at === undefined ? undefined : copy.readAgo(railAge(at * 1000, now()));
  };

  const [failure, setFailure] = createSignal<string | null>(null);
  let active = true;

  const refresh = (commands?: readonly string[]): void => {
    if (!active) return;

    setOrigin(rowsOrigin(host));
    setLines(emulator.playLines?.(commands ?? untrack(printed)) ?? []);
  };

  // OC8788e: one ask when the marks first show; after it the Daemon sends each change, so a frame asks nothing.
  let told = false;

  const ask = async (): Promise<void> => {
    let next: readonly string[] | undefined;

    try {
      const { commands, read_at } = await app.rpc("agent.printedCommands", { id: agent });

      if (!active) return;

      if (!told) {
        next = commands;
        setPrinted(commands);
        setReadAt(read_at);
      }
    } catch {
      // The record may not exist yet: no ▶ shows until it does.
    }

    refresh(next);
  };

  onSettled(() => {
    void ask();
    emulator.onFrame?.(refresh);

    return events.subscribe((event) => {
      if (event.name !== "agent.printedCommands" || event.data.id !== agent) return;

      told = true;
      setPrinted(event.data.commands);
      setReadAt(event.data.read_at);
      refresh(event.data.commands);
    });
  });

  // The marks sit beside the host, so the pointer moving onto a ▶ stays inside `region` and keeps it shown.
  const region = host.parentElement ?? host;

  makeEventListener(region, "mousemove", (move) => {
    const { height } = props.cell();
    const rows = rowsOrigin(host);

    setOrigin(rows);
    setHover(height > 0 ? Math.floor((move.clientY - rows.element.getBoundingClientRect().top - rows.padTop) / height) : null);
  });
  makeEventListener(region, "mouseleave", () => setHover(null));
  onCleanup(() => {
    active = false;
    setHover(null);
  });

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  const run = async (command: string): Promise<void> => {
    try {
      const opened = await app.rpc("agent.runPrinted", { id: agent, command });

      setFailure(null);
      rail.revealTerminal?.(opened.terminal_id);
    } catch (thrown) {
      setFailure(thrown instanceof Error ? plainFailure(thrown) : String(thrown));
    }
  };

  return (
    <div class="play-marks" style={{ "--play-row-height": `${props.cell().height}px`, "--play-cell-width": `${props.cell().width}px`, "--play-top": `${origin().padTop}px`, "--play-left": `${origin().padLeft}px` }}>
      <For each={lines()}>{(line) => (
        <PlayMark
          name={copy.runPrinted(line.command)}
          age={age()}
          row={line.row}
          column={line.column}
          shown={covers(hover(), line.row, line.span)}
          run={() => void run(line.command)}
        />
      )}</For>
    </div>
  );
};

const covers = (at: number | null, row: number, span: number): boolean => at !== null && at >= row && at < row + span;

/** U7889: shows the marks of the selected Agent's Terminal; they live and die with that selection, not with each refreshed row. */
export const PlayMarksHost = (props: { connected: ConnectedProject; selected: () => RailNode | null; screens: Screens; screen: () => HTMLElement | undefined }) => {
  const key = createMemo(() => {
    const node = props.selected();
    const terminal = doorTerminalId(node);

    return node && terminal !== null && props.screen() !== undefined && !viewOpening() ? `${node.id}\n${terminal}` : null;
  });

  return (
    <Show when={key()} keyed>
      {(pair) => {
        const [agent = "", terminal = ""] = pair.split("\n");
        const host = untrack(props.screen);

        return host ? <PlayMarks connected={props.connected} agent={agent} emulator={props.screens.emulatorFor(terminal)} host={host} cell={() => { const rows = props.screens.rows(terminal);

 return { height: rows?.height ?? 0, width: rows?.cellWidth ?? 0 }; }} /> : null;
      }}
    </Show>
  );
};
