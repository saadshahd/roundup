import { bindSurface } from "../state/surfaceStack";
import { createEffect, createMemo, For, Show } from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { CHORDS } from "../keys/chords";
import { modalOpen, registerKeys } from "../keys/registry";
import { copy } from "./copy";
import { agentsOf, homeOf } from "./place";
import { boardSession } from "./session";
import { mountBoardSurface, type SurfaceMount } from "./surface";
import "./styles.css";

const HEARTBEAT_MS = 10_000;

const registerPull = () => {
  const connected = useConnectedProject();

  registerKeys({ kind: "app" }, [{
    action: CHORDS["board.pull"],
    capture: () => ({
      available: () => !modalOpen(),
      invoke: () => {
        const { home } = homeOf(connected.rail.nodes, connected.rail.selected());

        if (home !== null) connected.board.toggle(home);
      },
    }),
  }]);
};

const BoardBody = (props: { home: string }) => {
  const connected = useConnectedProject();
  const session = createMemo(() => boardSession(connected, props.home));
  const agents = createMemo(() => agentsOf(connected.rail.nodes, props.home));
  const workstream = () => connected.rail.nodes.find(node => node.id === props.home)?.name;
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
  let canvasHost: HTMLDivElement | undefined;
  let surface: SurfaceMount | undefined;
  let acting = false;

  const nameOf = (id: string): string => id === "you" ? copy.you : agents().find(node => node.id === id)?.name ?? id;

  const close = () => {
    connected.board.close();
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

    const stopEvents = active.client.changed(home => {
      if (home === active.home) void active.load(() => surface?.sync());
    });

    const beat = setInterval(() => active.heartbeat(acting), HEARTBEAT_MS);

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
        <Show when={workstream()}>{name => <span class="board-workstream">{name()}</span>}</Show>
        <ul class="board-actors" role="list">
          <li class="board-actor" data-actor="you">
            <span class="board-dot" aria-hidden="true" />
            {copy.you}
          </li>
          <For each={agents()}>
            {agent => (
              <li class="board-actor" data-actor={agent.id}>
                <span class="board-dot" aria-hidden="true" />
                {agent.name}
              </li>
            )}
          </For>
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

  registerPull();

  return <Show when={connected.board.home()} keyed>{home => <BoardSurface home={home} />}</Show>;
};

const BoardSurface = (props: { home: string }) => {
  let host: HTMLElement | undefined;

  bindSurface({ id: "board", element: () => host, open: () => true });

  createEffect(() => host, shown => {
    const frame = shown?.closest<HTMLElement>(".window");

    frame?.setAttribute("data-main-area", "true");

    return () => frame?.removeAttribute("data-main-area");
  });

  return (
    <section
      class="board-centre"
      ref={element => {
        host = element;
      }}
      tabindex={-1}
      aria-label={copy.board}
      data-open="true"
    >
      <BoardBody home={props.home} />
    </section>
  );
};
