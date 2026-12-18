import { animate } from "motion";
import { For } from "solid-js";
import { actorColours } from "./excalidraw";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";
import { durationMs } from "../ui/reorderMotion";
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
  onCleanup,
  Show,
  untrack,
} from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { createPageVisible } from "../window/focus";
import { isRunning } from "../state/rail";
import { CHORDS } from "../keys/chords";
import { modalOpen, registerKeys } from "../keys/registry";
import { BoardHead } from "./BoardHead";
import { highlightMarks, presenceOf } from "./marks";
import { boardActions } from "./actions";
import { copy } from "./copy";
import {
  agentsOf,
  boardAgentKey,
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

/** The picker value of the row that starts the Board's own Agent. */
const NEW_BOARD_AGENT = "board-agent:new";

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
            railItem: connected.rail.selected(),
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

  const askable = createMemo(() =>
    agents().filter((node) => isRunning(node, connected.rail.exitOf(node))),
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

  const presence = createMemo(() => presenceOf(session().present(), agents()));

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

  const { requestText, send, polish } = boardActions({
    home: () => props.entry.home,
    session,
    surface: () => surface,
  });

  // SB13: the first row is the Board's own Agent, remembered per Board on this Mac; once it stops, the row starts a fresh one.
  const ownKey = () => boardAgentKey(connected.project.path, props.entry.home);
  const [ownId, setOwnId] = createSignal(localStorage.getItem(ownKey()));
  const [picked, setPicked] = createSignal<string | null>(null);

  const ownLive = () =>
    askable().find((node) => node.id === ownId()) ?? null;

  const options = createMemo(() => {
    const live = ownLive();

    return [
      live
        ? { value: live.id, label: live.name }
        : { value: NEW_BOARD_AGENT, label: copy.newBoardAgent },
      ...askable()
        .filter((node) => node !== live)
        .map((node) => ({ value: node.id, label: node.name })),
    ];
  });

  const preferred = () => {
    const last = picked() ?? session().agentAsked();

    return last === null || last === ownId()
      ? (ownLive()?.id ?? NEW_BOARD_AGENT)
      : last;
  };

  const startOwn = async (request: string) => {
    try {
      const node = await connected.app.rpc("agent.spawn", {
        cwd: connected.project.path,
        parent: props.entry.home,
        name: copy.boardAgent,
        prompt: await requestText(request),
        model: null,
        effort: null,
      });

      localStorage.setItem(ownKey(), node.id);
      setOwnId(node.id);
      setPicked(node.id);
    } catch {
      session().say(copy.boardAgentFailed);
    }
  };

  const sendTo = (value: string, request: string) => {
    if (value === NEW_BOARD_AGENT) return startOwn(request);

    setPicked(value);

    return send(value, request);
  };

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
        agents={askable()}
        options={options()}
        preferred={preferred()}
        send={(value, text) => void sendTo(value, text)}
        here={here()}
        away={away()}
        colours={colours()}
        selectionShown={selectionShown()}
        polish={polish}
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
      : presenceOf(session.present(), tabAgents()).here;
  });

  const tabColours = createMemo(() =>
    actorColours(
      document.documentElement,
      tabAgents().map((node) => node.id),
    ),
  );

  const visible = createPageVisible();

  const live = createMemo(
    () => visible() && connected.daemonExit() === null && tabAgents().some((node) => isRunning(node, null)),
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
  open: boolean;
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
    aria-expanded={props.open ? "true" : "false"}
    action="board.pull"
    bare
    onPointerDown={props.onPointerDown}
    onPointerMove={props.onPointerMove}
    onPointerUp={props.onPointerUp}
    onPointerCancel={props.onPointerUp}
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
    <For each={props.open ? [] : props.here}>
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
  };
};

export const BoardCentre = () => {
  const connected = useConnectedProject();
  const shown = () => boardOpen();
  const [host, setHost] = createSignal<HTMLElement>();
  const [frame, setFrame] = createSignal<HTMLElement>();
  const [progress, setProgress] = createSignal(0, { ownedWrite: true });
  const at = () => untrack(progress);
  let motion: { stop(): void } | undefined;

  registerPull();
  bindSurface({ id: "board", element: frame, open: () => shown() !== null });

  const place = createMemo(() =>
    homeOf(connected.rail.nodes, connected.rail.selected()),
  );

  const pull = () =>
    pullWorkstream({
      projectPath: connected.project.path,
      ...place(),
      railItem: connected.rail.selected(),
    });

  const stopMotion = () => {
    motion?.stop();
    motion = undefined;
  };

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
      <BoardTabButton
        open={shown() !== null}
        progress={progress}
        here={tab.here()}
        colours={tab.colours()}
        onPointerDown={drag.onPointerDown}
        onPointerMove={drag.onPointerMove}
        onPointerUp={drag.settle}
        onClick={drag.onTabClick}
      />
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
    </div>
  );
};
