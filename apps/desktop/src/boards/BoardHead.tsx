import type { RailNode } from "@contracts/agent/RailNode";
import { For, Show } from "solid-js";
import { BusyButton } from "../ui/BusyButton";
import { Tip } from "../ui/Tip";
import { AgentAsk } from "./AgentAsk";
import { copy } from "./copy";
import type { BoardOpen } from "./open";
import type { BoardSession } from "./session";

export const BoardHead = (props: {
  entry: BoardOpen;
  session: BoardSession;
  agents: readonly RailNode[];
  here: readonly RailNode[];
  away: readonly RailNode[];
  colours: ReadonlyMap<string, string>;
  selectionShown: boolean;
  ask: (agent: RailNode, question: string) => void | Promise<void>;
  polish: (agent: RailNode) => void | Promise<void>;
  draw: (agent: RailNode, request: string) => void | Promise<boolean>;
}) => (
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
      <For each={props.here}>
        {(agent) => (
          <li class="board-actor" data-actor={agent.id}>
            <Show when={props.colours.get(agent.id)}>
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
      <Show when={props.away.length > 0}>
        <li class="board-actor" data-board-absent>
          <Tip
            kind="changing"
            text={props.away.map((node) => node.name).join(", ")}
          >
            {(trigger) => (
              <span {...trigger()} class="board-actor-name" tabindex="0">
                {copy.absent(props.away.length)}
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
      {props.session.notice()}
    </span>
    <div class="board-head-actions">
      <Show when={props.selectionShown}>
        <div
          class="board-selection"
          role="toolbar"
          aria-label={copy.selectionLabel}
        >
          <AgentAsk
            label={copy.askAbout}
            field={copy.questionLabel}
            agents={props.agents}
            preferred={props.session.agentAsked()}
            enabled
            onSend={props.ask}
            showReason
          />
          <BusyButton
            kind="quiet"
            class="board-action"
            busyLabel={copy.working}
            disabled={props.agents.length === 0}
            onClick={() => {
              const agent =
                props.agents.find(
                  (node) => node.id === props.session.agentAsked(),
                ) ?? props.agents[0];

              return agent ? props.polish(agent) : undefined;
            }}
          >
            {copy.polish}
          </BusyButton>
        </div>
      </Show>
      <AgentAsk
        label={copy.drawWith}
        field={copy.requestLabel}
        agents={props.agents}
        preferred={props.session.agentAsked()}
        enabled
        onSend={props.draw}
        showReason={!props.selectionShown}
      />
      <Show when={props.session.polished()}>
        <BusyButton
          kind="quiet"
          class="board-action"
          busyLabel={copy.working}
          onClick={() => props.session.undoPolish()}
        >
          {copy.undo}
        </BusyButton>
      </Show>
    </div>
  </header>
);
