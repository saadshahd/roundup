import { BusyButton } from "../ui/BusyButton";
import type { RailNode } from "@contracts/agent/RailNode";
import type { BoardElement } from "./excalidraw";
import { actorColours } from "./excalidraw";
import { bindSurface } from "../state/surfaceStack";
import { Tip } from "../ui/Tip";
import {
  createEffect,
  createMemo,
  createSignal,
  For,
  onCleanup,
  Show,
} from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { CHORDS } from "../keys/chords";
import { modalOpen, registerKeys } from "../keys/registry";
import { AgentAsk } from "./AgentAsk";
import { askPrompt, drawPrompt, polishPrompt } from "./prompts";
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

const PRESENT_MS = 30_000;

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

  const presentIds = createMemo(
    () =>
      new Set(
        session()
          .present()
          .filter(
            (entry) =>
              entry.actor.kind === "agent" &&
              (entry.age_ms <= PRESENT_MS || entry.acting),
          )
          .map((entry) => entry.actor.id),
      ),
  );

  const here = createMemo(() =>
    agents().filter((node) => presentIds().has(node.id)),
  );

  const away = createMemo(() =>
    agents().filter((node) => !presentIds().has(node.id)),
  );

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
    () => {
      const present = session().answering();
      const nodes = agents();

      const known = new Set(
        session()
          .items()
          .map((item) => item.id),
      );

      const colours = actorColours(
        document.documentElement,
        nodes.map((node) => node.id),
      );

      return present.flatMap((actor) => {
        const ids = actor.holding.filter((id) => known.has(id));

        return ids.length === 0
          ? []
          : [
              {
                actor: actor.actor.id,
                name: nameOf(actor.actor.id),
                colour: colours.get(actor.actor.id) ?? "",
                ids,
              },
            ];
      });
    },
    (marks) => surface?.highlight(marks),
  );

  const scope = async (elements: readonly BoardElement[]) => ({
    home: props.entry.home,
    revision: session().revision(),
    elements,
    svg: (await surface?.exportSvg(elements)) ?? "",
  });

  const ask = async (agent: RailNode, question: string) => {
    const elements = surface?.selected() ?? [];

    await session().prompt(
      agent.id,
      askPrompt(question, await scope(elements)),
    );
  };

  const polish = async (agent: RailNode) => {
    const elements = surface?.selected() ?? [];

    const rough = session()
      .items()
      .filter((item) => elements.some((element) => element.id === item.id));

    await session().startPolish(
      agent.id,
      agent.name,
      rough,
      polishPrompt(await scope(elements)),
    );
  };

  const draw = (agent: RailNode, request: string) =>
    session().prompt(
      agent.id,
      drawPrompt(
        request,
        props.entry.home,
        session().revision(),
        surface?.inView() ?? [],
      ),
    );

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
      <header class="board-head">
        <span class="board-name">{copy.board}</span>
        <Show when={props.entry.workstream}>
          {(name) => <span class="board-workstream">{name()}</span>}
        </Show>
        <ul class="board-actors" role="list">
          <li class="board-actor" data-actor="you">
            <span class="board-dot" aria-hidden="true" />
            <span class="board-actor-name">{copy.you}</span>
          </li>
          <For each={here()}>
            {(agent) => (
              <li class="board-actor" data-actor={agent.id}>
                <Show when={colours().get(agent.id)}>
                  {(colour) => (
                    <span
                      class="board-dot"
                      aria-hidden="true"
                      style={{ "--accent": colour() }}
                    />
                  )}
                </Show>
                <Tip kind="changing" text={agent.name}>
                  {(trigger) => (
                    <span {...trigger()} class="board-actor-name" tabindex="0">
                      {agent.name}
                    </span>
                  )}
                </Tip>
              </li>
            )}
          </For>
          <Show when={away().length > 0}>
            <li class="board-actor" data-board-absent>
              <Tip
                kind="changing"
                text={away()
                  .map((node) => node.name)
                  .join(", ")}
              >
                {(trigger) => (
                  <span {...trigger()} class="board-actor-name" tabindex="0">
                    {copy.absent(away().length)}
                  </span>
                )}
              </Tip>
            </li>
          </Show>
        </ul>
        <span
          class="board-status"
          role="status"
          aria-live="polite"
          data-board-status
        >
          {session().notice()}
        </span>
        <div class="board-head-actions">
          <Show when={selectionShown()}>
            <div
              class="board-selection"
              role="toolbar"
              aria-label={copy.selectionLabel}
            >
              <AgentAsk
                label={copy.askAbout}
                field={copy.questionLabel}
                agents={agents()}
                preferred={session().agentAsked()}
                enabled
                onSend={ask}
                showReason
              />
              <BusyButton
                kind="quiet"
                class="board-action"
                busyLabel={copy.working}
                disabled={agents().length === 0}
                onClick={() => {
                  const agent =
                    agents().find(
                      (node) => node.id === session().agentAsked(),
                    ) ?? agents()[0];

                  return agent ? polish(agent) : undefined;
                }}
              >
                {copy.polish}
              </BusyButton>
            </div>
          </Show>
          <AgentAsk
            label={copy.drawWith}
            field={copy.requestLabel}
            agents={agents()}
            preferred={session().agentAsked()}
            enabled
            onSend={draw}
            showReason={!selectionShown()}
          />
          <Show when={session().polished()}>
            <BusyButton
              kind="quiet"
              class="board-action"
              busyLabel={copy.working}
              onClick={() => session().undoPolish()}
            >
              {copy.undo}
            </BusyButton>
          </Show>
        </div>
      </header>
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
