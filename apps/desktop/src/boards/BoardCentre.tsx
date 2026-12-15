import { bindSurface } from "../state/surfaceStack";
import { Tip } from "../ui/Tip";
import { actorColours } from "./excalidraw";
import { createEffect, createMemo, For, onCleanup, Show } from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { CHORDS } from "../keys/chords";
import { modalOpen, registerKeys } from "../keys/registry";
import { copy } from "./copy";
import { agentsOf, boardOpen, closeBoard, homeOf, pullWorkstream, type BoardOpen } from "./open";
import { boardSession } from "./session";
import { mountBoardSurface, type SurfaceMount } from "./surface";
import "./styles.css";

const HEARTBEAT_MS = 10_000;

const PRESENT_MS = 30_000;

const registerPull = () => {
  const connected = useConnectedProject();

  registerKeys({ kind: "app" }, [{
    action: CHORDS["board.pull"],
    capture: () => ({
      available: () => !modalOpen(),
      invoke: () => pullWorkstream({ projectPath: connected.project.path, ...homeOf(connected.rail.nodes, connected.rail.selected()) }),
    }),
  }]);
};

const BoardBody = (props: { entry: BoardOpen }) => {
  const connected = useConnectedProject();
  const session = createMemo(() => boardSession(connected, props.entry.home));
  const agents = createMemo(() => agentsOf(connected.rail.nodes, props.entry.home));
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
  let canvasHost: HTMLDivElement | undefined;
  let surface: SurfaceMount | undefined;
  let acting = false;

  const presentIds = createMemo(() => new Set(session().present().filter(entry => entry.actor.kind === "agent" && (entry.age_ms <= PRESENT_MS || entry.acting)).map(entry => entry.actor.id)));
  const here = createMemo(() => agents().filter(node => presentIds().has(node.id)));
  const away = createMemo(() => agents().filter(node => !presentIds().has(node.id)));
  const colours = createMemo(() => actorColours(document.documentElement, agents().map(node => node.id)));

  const nameOf = (id: string): string => id === "you" ? copy.you : agents().find(node => node.id === id)?.name ?? id;

  const close = () => {
    closeBoard();
    opener?.focus();
  };

  createEffect(() => session(), active => {
    if (canvasHost) {
      surface?.dispose();
      surface = mountBoardSurface({
        host: canvasHost,
        user: "you",
        agentIds: () => agents().map(node => node.id),
        items: () => active.items(),
        onElements: changed => {
          void active.applyElements(changed, "you", nameOf, () => surface?.sync());
        },
        onGesture: down => {
          acting = down;
          active.heartbeat(down);
        },
        onError: () => active.say(copy.loadFailed),
        library: { load: active.client.readLibrary, save: active.client.saveLibrary },
      });
      surface.sync();
    }

    void active.load(() => surface?.sync());
    active.heartbeat(false);
    void active.refreshPresence();

    const stopEvents = active.client.changed(home => {
      if (home === active.home) {
        void active.load(() => surface?.sync());
        void active.refreshPresence();
      }
    });

    const beat = setInterval(() => {
      active.heartbeat(acting);
      void active.refreshPresence();
    }, HEARTBEAT_MS);

    return () => {
      stopEvents();
      clearInterval(beat);
      surface?.dispose();
      surface = undefined;
    };
  });

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape" && !event.defaultPrevented) {
      event.preventDefault();
      close();
    }
  };

  return (
    <div class="board-inner" onKeyDown={onKeyDown}>
      <header class="board-head">
        <span class="board-name">{copy.board}</span>
        <Show when={props.entry.workstream}>{name => <span class="board-workstream">{name()}</span>}</Show>
        <ul class="board-actors" role="list">
          <li class="board-actor" data-actor="you">
            <span class="board-dot" aria-hidden="true" />
            <span class="board-actor-name">{copy.you}</span>
          </li>
          <For each={here()}>
            {agent => (
              <li class="board-actor" data-actor={agent.id}>
                <Show when={colours().get(agent.id)}>{colour => <span class="board-dot" aria-hidden="true" style={{ background: colour() }} />}</Show>
                <Tip kind="changing" text={agent.name}>{trigger => <span {...trigger()} class="board-actor-name" tabindex="0">{agent.name}</span>}</Tip>
              </li>
            )}
          </For>
          <Show when={away().length > 0}>
            <li class="board-actor" data-board-absent>
              <Tip kind="changing" text={away().map(node => node.name).join(", ")}>{trigger => <span {...trigger()} class="board-actor-name" tabindex="0">{copy.absent(away().length)}</span>}</Tip>
            </li>
          </Show>
        </ul>
        <span class="board-status" role="status" aria-live="polite" data-board-status>{session().notice()}</span>
      </header>
      <div class="board-body" data-board-host ref={element => {
        canvasHost = element;
      }} />
    </div>
  );
};

export const BoardCentre = () => {
  const connected = useConnectedProject();
  const shown = () => boardOpen();
  let host: HTMLElement | undefined;

  registerPull();
  bindSurface({ id: "board", element: () => host, open: () => shown() !== null });

  createEffect(() => [boardOpen(), connected.project.path] as const, ([entry, path]) => {
    if (entry !== null && entry.projectPath !== path) closeBoard();
  });

  createEffect(() => [host, shown() !== null] as const, ([frame, open], previous) => {
    if (previous !== undefined) return undefined;

    if (open) frame?.closest<HTMLElement>(".window")?.setAttribute("data-main-area", "true");

    return () => frame?.closest<HTMLElement>(".window")?.removeAttribute("data-main-area");
  });

  onCleanup(() => {
    queueMicrotask(() => {
      if (boardOpen()?.projectPath === connected.project.path) closeBoard();
    });
  });

  return (
    <section
      class="board-centre"
      ref={element => {
        host = element;
      }}
      tabindex={-1}
      aria-label={copy.board}
      data-open={String(shown() !== null)}
      inert={shown() === null}
    >
      <Show when={shown()} keyed>{entry => <BoardBody entry={entry} />}</Show>
    </section>
  );
};
