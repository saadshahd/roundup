import { createEventListener } from "@solid-primitives/event-listener";
import { animate } from "motion";
import { actorColours } from "./excalidraw";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { durationMs } from "../ui/reorderMotion";
import { createWindowAttribute } from "../ui/windowAttribute";
import {
  bounded,
  DRAG_START_PX,
  opensOnRelease,
  speedOf,
  type Sample,
} from "./handle";
import { bindSurface } from "../state/surfaceStack";
import {
  createEffect,
  createMemo,
  createSignal,
  For,
  onCleanup,
  onSettled,
  Show,
  untrack,
} from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { createPageVisible } from "../window/focus";
import { isRunning } from "../state/rail";
import { CHORDS } from "../keys/chords";
import { modalOpen, registerKeys } from "../keys/registry";
import { createBoardFocus } from "./focus";
import { boardKeydown, boardShortcuts } from "./keys";
import { NoteLayer, NotePill, SelectionActions } from "./BoardNotes";
import { highlightMarks, presentAgents } from "./marks";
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
import {
  EMPTY_VIEW,
  mountBoardSurface,
  type BoardView,
  type SurfaceMount,
} from "./surface";
import "./styles.css";

const HEARTBEAT_MS = 10_000;

let settle: (() => Promise<void>) | undefined;

const bindSettle = (next: (() => Promise<void>) | undefined) => {
  settle = next;
};

const settled = () => settle?.() ?? Promise.resolve();

const registerPull = (shut: () => void) => {
  const connected = useConnectedProject();

  registerKeys({ kind: "app" }, [
    {
      action: CHORDS["board.pull"],
      capture: () => ({
        available: () => !modalOpen(),
        invoke: () =>
          boardOpen() !== null
            ? shut()
            : pullWorkstream({
                projectPath: connected.project.path,
                ...homeOf(connected.rail.nodes, connected.rail.selected()),
                railItem: connected.rail.selected(),
              }),
      }),
    },
  ]);
};

const BoardBody = (props: {
  entry: BoardOpen;
  shut: () => void;
  bind: (settle: (() => Promise<void>) | undefined) => void;
}) => {
  const connected = useConnectedProject();
  const session = createMemo(() => boardSession(connected, props.entry.home));

  const agents = createMemo(() =>
    agentsOf(connected.rail.nodes, props.entry.home),
  );

  let canvasHost: HTMLDivElement | undefined;
  let surface: SurfaceMount | undefined;
  let acting = false;
  const [inner, setInner] = createSignal<HTMLElement>();

  const { refocus, ready } = createBoardFocus({
    surface: () => surface,
    centre: () => canvasHost?.closest<HTMLElement>(".board-centre"),
    editorClosed: () => session().notes.editor() === null,
  });

  onSettled(() => {
    props.bind(() => surface?.settle() ?? Promise.resolve());

    return () => props.bind(undefined);
  });

  const [selection, setSelection] = createSignal<readonly string[]>([]);

  const [view, setView] = createSignal<BoardView>(EMPTY_VIEW);

  const nameOf = (id: string): string =>
    id === "you"
      ? copy.you
      : (agents().find((node) => node.id === id)?.name ?? id);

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
          onView: (next) => {
            setView(next);
            active.notes.setLive(next.live);
          },
          onGesture: (down) => {
            acting = down;
            active.heartbeat(down);
          },
          onError: () => active.say(copy.loadFailed),
          onReady: ready,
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
        active.notes.setLive(null);
      };
    },
  );

  createEffect(
    () => highlightMarks(session(), agents(), nameOf),
    (marks) => surface?.highlight(marks),
  );

  const { polish, sendNotes } = boardActions({
    home: () => props.entry.home,
    session,
    surface: () => surface,
  });

  createEventListener(
    inner,
    "keydown",
    boardKeydown({
      surface: () => surface,
      acting: () => acting,
      shut: () => props.shut(),
      refocus,
    }),
    true,
  );

  const onKeyDown = boardShortcuts({
    session,
    selection,
  });

  return (
    <div
      class="board-inner"
      onKeyDown={onKeyDown}
      ref={setInner}
    >
      <div class="board-body">
        <div
          class="board-canvas"
          data-board-host
          ref={(element) => {
            canvasHost = element;
          }}
        />
        <NoteLayer store={session().notes} view={view()} />
        <div class="board-dock app-popover">
          <SelectionActions
            store={session().notes}
            selection={selection()}
            working={session().polishing()}
            onPolish={() => void polish()}
          />
          <NotePill
            store={session().notes}
            notice={session().notice()}
            working={session().polishing()}
            polished={session().polished()}
            onSend={() => void sendNotes()}
            onUndo={() => void session().undoPolish()}
          />
        </div>
      </div>
    </div>
  );
};

const useTabPresence = (
  connected: ReturnType<typeof useConnectedProject>,
  place: () => { home: string | null },
  shut: () => boolean,
) => {
  const tabAgents = createMemo(() => {
    const home = place().home;

    return home === null ? [] : agentsOf(connected.rail.nodes, home);
  });

  const tabSession = createMemo(() => {
    const home = place().home;

    return home === null ? null : boardSession(connected, home);
  });

  const tabHere = createMemo(() => {
    const session = tabSession();

    return session === null
      ? []
      : presentAgents(session.present(), tabAgents());
  });

  const tabColours = createMemo(() =>
    actorColours(
      document.documentElement,
      tabAgents().map((node) => node.id),
    ),
  );

  const visible = createPageVisible();

  const live = createMemo(
    () =>
      visible() &&
      connected.daemonExit() === null &&
      tabAgents().some((node) => isRunning(node, null)),
  );

  createEffect(
    () => [tabSession(), shut(), live()] as const,
    ([session, shut, awake]) => {
      if (session === null || !shut || !awake) return;

      void session.refreshPresence();

      const beat = setInterval(
        () => void session.refreshPresence(),
        HEARTBEAT_MS,
      );

      return () => clearInterval(beat);
    },
  );

  return { here: tabHere, colours: tabColours };
};

const BoardTabButton = (props: {
  progress: () => number;
  here: { id: string }[];
  colours: Map<string, string>;
  onPointerDown: (event: PointerEvent) => void;
  onPointerMove: (event: PointerEvent) => void;
  onPointerUp: (event: PointerEvent) => void;
  onClick: () => void;
}) => (
  <IconButton
    class="board-tab"
    aria-label={copy.board}
    action="board.pull"
    bare
    onPointerDown={props.onPointerDown}
    onPointerMove={props.onPointerMove}
    onPointerUp={props.onPointerUp}
    onPointerCancel={props.onPointerUp}
    onLostPointerCapture={props.onPointerUp}
    onClick={props.onClick}
  >
    <span
      class="board-tab-chevron"
      style={{
        transform: `rotate(${Math.min(1, Math.max(0, props.progress())) * 180}deg)`,
      }}
    >
      <Icon name="down" />
    </span>
    <For each={props.here}>
      {(agent) => (
        <span
          class="board-dot"
          data-tab-dot={agent.id}
          aria-hidden="true"
          style={{ "--accent": props.colours.get(agent.id) }}
        />
      )}
    </For>
  </IconButton>
);

type TabDragDeps = {
  shown: () => object | null;
  place: () => { home: string | null };
  pull: () => void;
  at: () => number;
  setProgress: (value: number) => void;
  moveTo: (target: number, done?: () => void) => void;
  stopMotion: () => void;
  grabbed: () => boolean;
  height: () => number;
};

const useTabDrag = (deps: TabDragDeps) => {
  let dragging = false;
  let moved = false;
  let press: { y: number; start: number; height: number } | undefined;
  let samples: Sample[] = [];

  const settle = (event: PointerEvent) => {
    if (press === undefined) return;

    samples.push({ t: event.timeStamp, y: event.clientY });

    if (dragging) {
      const open = opensOnRelease(
        speedOf(samples, event.timeStamp),
        Math.min(1, Math.max(0, deps.at())),
      );

      dragging = false;
      deps.moveTo(open ? 1 : 0, open ? undefined : closeBoard);
    }

    press = undefined;
  };

  const onPointerDown = (event: PointerEvent) => {
    if (event.button !== 0) return;

    const grabbed = deps.grabbed();

    deps.stopMotion();

    if (event.currentTarget instanceof HTMLElement)
      event.currentTarget.setPointerCapture?.(event.pointerId);
    press = {
      y: event.clientY,
      start: deps.at(),
      height: Math.max(1, deps.height()),
    };
    samples = [{ t: event.timeStamp, y: event.clientY }];
    moved = grabbed;
    dragging = grabbed;
  };

  const onPointerMove = (event: PointerEvent) => {
    if (press === undefined) return;

    const travel = event.clientY - press.y;

    if (!dragging) {
      if (Math.abs(travel) < DRAG_START_PX) return;

      if (deps.shown() === null && deps.place().home === null) {
        press = undefined;

        return;
      }

      dragging = true;
      moved = true;

      if (deps.shown() === null) deps.pull();
    }

    samples.push({ t: event.timeStamp, y: event.clientY });
    deps.setProgress(
      bounded(press.start * press.height + travel, press.height) / press.height,
    );
  };

  const [tabDragging, setTabDragging] = createSignal(false);

  const onTabPointerDown = (event: PointerEvent) => {
    setTabDragging(true);
    onPointerDown(event);
  };

  const onTabPointerUp = (event: PointerEvent) => {
    settle(event);
    setTimeout(() => setTabDragging(false));
  };

  const onTabClick = () => {
    if (moved) {
      moved = false;

      return;
    }

    if (deps.shown() === null) deps.pull();
    else deps.moveTo(0, closeBoard);
  };

  return {
    dragging: () => dragging,
    settle,
    onPointerDown,
    onPointerMove,
    onTabClick,
    tabDragging,
    onTabPointerDown,
    onTabPointerUp,
  };
};

export const BoardCentre = () => {
  const connected = useConnectedProject();
  const shown = () => boardOpen();

  const place = createMemo(() =>
    homeOf(connected.rail.nodes, connected.rail.selected()),
  );

  const pull = () =>
    pullWorkstream({
      projectPath: connected.project.path,
      ...place(),
      railItem: connected.rail.selected(),
    });

  const [host, setHost] = createSignal<HTMLElement>();
  const [frame, setFrame] = createSignal<HTMLElement>();
  const [progress, setProgress] = createSignal(0, { ownedWrite: true });
  const at = () => untrack(progress);
  let motion: { stop(): void } | undefined;

  bindSurface({ id: "board", element: frame, open: () => shown() !== null });

  const stopMotion = () => {
    motion?.stop();
    motion = undefined;
  };

  const shut = () => {
    if (shown() !== null) void settled().then(() => moveTo(0, closeBoard));
  };

  registerPull(() => shut());

  const moveTo = (target: number, done?: () => void) => {
    stopMotion();

    const seconds = durationMs("--duration-key") / 1000;

    if (connected.reducedMotion() || at() === target || !(seconds > 0)) {
      setProgress(target);
      done?.();

      return;
    }

    motion = animate(at(), target, {
      duration: seconds,
      ease: "easeOut",
      onUpdate: setProgress,
      onComplete: () => {
        motion = undefined;
        done?.();
      },
    });
  };

  createEffect(
    () => shown() !== null,
    (open) => {
      if (drag.dragging()) return;

      if (open) moveTo(1);
      else {
        stopMotion();
        setProgress(0);
      }
    },
  );

  onCleanup(stopMotion);

  createEffect(
    () =>
      [boardOpen(), connected.project.path, connected.rail.selected()] as const,
    ([entry, path, selected]) => {
      if (
        entry !== null &&
        (entry.projectPath !== path || entry.railItem !== selected)
      )
        closeBoard();
    },
  );

  const tab = useTabPresence(connected, place, () => shown() === null);

  const drag = useTabDrag({
    shown,
    place,
    pull,
    at,
    setProgress,
    moveTo,
    stopMotion,
    grabbed: () => motion !== undefined,
    height: () => host()?.offsetHeight ?? 1,
  });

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

  createWindowAttribute("data-board-centre", host, () => shown() === null ? null : "open");

  onCleanup(() => {
    queueMicrotask(() => {
      if (boardOpen()?.projectPath === connected.project.path) closeBoard();
    });
  });

  return (
    <div
      class="board-frame"
      ref={setFrame}
      data-open={String(shown() !== null)}
      style={{ "--board-progress": String(progress()) }}
    >
      <section
        class="board-centre"
        ref={setHost}
        tabindex={-1}
        aria-label={copy.board}
        data-open={String(shown() !== null)}
        inert={shown() === null}
      >
        <Show when={shown()} keyed>
          {(entry) => (
            <>
              <BoardBody entry={entry} shut={shut} bind={bindSettle} />
              <IconButton
                class="board-lip"
                aria-label={copy.closeBoard}
                tabindex={-1}
                bare
                onPointerDown={drag.onPointerDown}
                onPointerMove={drag.onPointerMove}
                onPointerUp={drag.settle}
                onPointerCancel={drag.settle}
                onClick={drag.onTabClick}
              >
                <span class="board-lip-grip" aria-hidden="true" />
              </IconButton>
            </>
          )}
        </Show>
      </section>
      <Show when={(shown() === null || drag.tabDragging()) && place().home !== null}>
        <BoardTabButton
          progress={progress}
          here={tab.here()}
          colours={tab.colours()}
          onPointerDown={drag.onTabPointerDown}
          onPointerMove={drag.onPointerMove}
          onPointerUp={drag.onTabPointerUp}
          onClick={drag.onTabClick}
        />
      </Show>
    </div>
  );
};
