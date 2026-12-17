import { bindSurface } from "../state/surfaceStack";
import { Tip } from "../ui/Tip";
import { actorColours } from "./excalidraw";
import { createEffect, createMemo, createSignal, For, onCleanup, Show } from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { CHORDS } from "../keys/chords";
import { modalOpen, registerKeys } from "../keys/registry";
import { copy } from "./copy";
import { agentsOf, homeOf } from "./place";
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

  const presentIds = createMemo(() => new Set(session().present().filter(entry => entry.actor.kind === "agent" && (entry.age_ms <= PRESENT_MS || entry.acting)).map(entry => entry.actor.id)));
  const here = createMemo(() => agents().filter(node => presentIds().has(node.id)));
  const away = createMemo(() => agents().filter(node => !presentIds().has(node.id)));
  const colours = createMemo(() => actorColours(document.documentElement, agents().map(node => node.id)));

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
        <Show when={workstream()}>{name => <span class="board-workstream">{name()}</span>}</Show>
        <ul class="board-actors" role="list">
          <li class="board-actor" data-actor="you">
            <span class="board-dot" aria-hidden="true" />
            <span class="board-actor-name">{copy.you}</span>
          </li>
          <For each={here()}>
            {agent => (
              <li class="board-actor" data-actor={agent.id}>
                <Show when={colours().get(agent.id)}>{colour => <span class="board-dot" aria-hidden="true" style={{ "--accent": colour() }} />}</Show>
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

  registerPull();

  return <Show when={connected.board.home()} keyed>{home => <BoardSurface home={home} />}</Show>;
};

const BoardSurface = (props: { home: string }) => {
  const [host, setHost] = createSignal<HTMLElement>();

  bindSurface({ id: "board", element: host, open: () => true });

  createEffect(() => host(), shown => {
    const frame = shown?.closest<HTMLElement>(".window");

    frame?.setAttribute("data-main-area", "true");

    return () => frame?.removeAttribute("data-main-area");
  });

  return (
    <section
      class="board-centre"
      ref={setHost}
      tabindex={-1}
      aria-label={copy.board}
      data-open="true"
    >
      <BoardBody home={props.home} />
    </section>
  );
};
