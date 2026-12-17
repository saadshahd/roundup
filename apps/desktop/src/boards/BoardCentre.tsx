import { actorColours } from "./excalidraw";
import { bindSurface } from "../state/surfaceStack";
import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  Show,
} from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { CHORDS } from "../keys/chords";
import { modalOpen, registerKeys } from "../keys/registry";
import { BoardHead } from "./BoardHead";
import { highlightMarks, presenceOf } from "./marks";
import { boardActions } from "./actions";
import { copy } from "./copy";
import {
  agentsOf,
  boardOpen,
  closeBoard,
  homeOf,
  pullWorkstream,
  type BoardOpen,
} from "./open";
import { boardSession } from "./session";
import { mountBoardSurface, type SurfaceMount } from "./surface";
import "./styles.css";

const HEARTBEAT_MS = 10_000;

const registerPull = () => {
  const connected = useConnectedProject();

  registerKeys({ kind: "app" }, [
    {
      action: CHORDS["board.pull"],
      capture: () => ({
        available: () => !modalOpen(),
        invoke: () =>
          pullWorkstream({
            projectPath: connected.project.path,
            ...homeOf(connected.rail.nodes, connected.rail.selected()),
          }),
      }),
    },
  ]);
};

const BoardBody = (props: { entry: BoardOpen }) => {
  const connected = useConnectedProject();
  const session = createMemo(() => boardSession(connected, props.entry.home));

  const agents = createMemo(() =>
    agentsOf(connected.rail.nodes, props.entry.home),
  );

  const opener =
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : undefined;

  let canvasHost: HTMLDivElement | undefined;
  let surface: SurfaceMount | undefined;
  let acting = false;
  const [selection, setSelection] = createSignal<readonly string[]>([]);

  const selectionShown = () => selection().length > 0;

  const presence = createMemo(() =>
    presenceOf(session().present(), agents()),
  );

  const here = () => presence().here;
  const away = () => presence().away;

  const colours = createMemo(() =>
    actorColours(
      document.documentElement,
      agents().map((node) => node.id),
    ),
  );

  const nameOf = (id: string): string =>
    id === "you"
      ? copy.you
      : (agents().find((node) => node.id === id)?.name ?? id);

  const close = () => {
    closeBoard();
    opener?.focus();
  };

  createEffect(
    () => session(),
    (active) => {
      if (canvasHost) {
        surface?.dispose();
        surface = mountBoardSurface({
          host: canvasHost,
          user: "you",
          agentIds: () => agents().map((node) => node.id),
          items: () => active.items(),
          onElements: (changed) => {
            void active.applyElements(changed, "you", nameOf, () =>
              surface?.sync(),
            );
          },
          onSelect: setSelection,
          onGesture: (down) => {
            acting = down;
            active.heartbeat(down);
          },
          onError: () => active.say(copy.loadFailed),
          library: {
            load: active.client.readLibrary,
            save: active.client.saveLibrary,
          },
        });
        surface.sync();
      }

      void active.load(() => surface?.sync());
      active.heartbeat(false);
      void active.refreshPresence();

      const reload = () => {
        const before = active.polished();

        return active.load(() => surface?.sync(!before && active.polished()));
      };

      const stopEvents = active.client.changed((home) => {
        if (home === active.home) {
          void reload();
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
    },
  );

  createEffect(
    () => highlightMarks(session(), agents(), nameOf),
    (marks) => surface?.highlight(marks),
  );

  const { ask, polish, draw } = boardActions({
    home: () => props.entry.home,
    session,
    surface: () => surface,
  });

  const onKeyDown = (event: KeyboardEvent) => {
    if (
      event.key === "z" &&
      (event.metaKey || event.ctrlKey) &&
      !event.shiftKey &&
      session().polished()
    ) {
      event.preventDefault();
      void session().undoPolish();

      return;
    }

    if (event.key === "Escape" && !event.defaultPrevented) {
      event.preventDefault();
      close();
    }
  };

  return (
    <div class="board-inner" onKeyDown={onKeyDown}>
      <BoardHead
        entry={props.entry}
        session={session()}
        agents={agents()}
        here={here()}
        away={away()}
        colours={colours()}
        selectionShown={selectionShown()}
        ask={ask}
        polish={polish}
        draw={draw}
      />
      <div
        class="board-body"
        data-board-host
        ref={(element) => {
          canvasHost = element;
        }}
      />
    </div>
  );
};

export const BoardCentre = () => {
  const connected = useConnectedProject();
  const shown = () => boardOpen();
  const [host, setHost] = createSignal<HTMLElement>();

  registerPull();
  bindSurface({ id: "board", element: host, open: () => shown() !== null });

  createEffect(
    () => [boardOpen(), connected.project.path] as const,
    ([entry, path]) => {
      if (entry !== null && entry.projectPath !== path) closeBoard();
    },
  );

  createEffect(
    () => [host(), shown() !== null] as const,
    ([frame, open], previous) => {
      if (previous !== undefined) return undefined;

      if (open)
        frame
          ?.closest<HTMLElement>(".window")
          ?.setAttribute("data-main-area", "true");

      return () =>
        frame
          ?.closest<HTMLElement>(".window")
          ?.removeAttribute("data-main-area");
    },
  );

  onCleanup(() => {
    queueMicrotask(() => {
      if (boardOpen()?.projectPath === connected.project.path) closeBoard();
    });
  });

  return (
    <section
      class="board-centre"
      ref={setHost}
      tabindex={-1}
      aria-label={copy.board}
      data-open={String(shown() !== null)}
      inert={shown() === null}
    >
      <Show when={shown()} keyed>
        {(entry) => <BoardBody entry={entry} />}
      </Show>
    </section>
  );
};
