import { makeEventListener } from "@solid-primitives/event-listener";
import { StateMark } from "../ink/StateMark";
import { copy } from "./copy";
import { createRestartable } from "../ink/restartable";
import { createEffect, createMemo, createSignal, Show, untrack } from "solid-js";
import type { Event as DaemonEvent } from "@contracts/Event";
import type { RailNode } from "@contracts/agent/RailNode";
import type { AgentResources } from "@contracts/project/AgentResources";
import { useConnectedProject } from "../state/connectedProject";
import { Icon } from "../ink/Icon";
import { Tip } from "../ui/Tip";
import { cpuText, MISSING, sizeText } from "./format";
import { WorktreeControl } from "../changes/WorktreeControl";
import { MarkDoneCheck } from "../header/MarkDoneCheck";
import "./styles.css";
import { isDoor } from "../state/doorNode";

/** RE8934d: the Agent an Event says moved its numbers (status, tool call, Worktree, resources changed); the strip reads again on each, never on a timer. */
const movedBy = (event: DaemonEvent): string | null =>
  event.name === "agent.status" ? (event.data.status.kind === "working" ? event.data.id : null) : event.name === "agent.toolCall" || event.name === "agent.resourcesChanged" || event.name === "agent.worktreeState" ? event.data.id : null;

const isRunning = (node: RailNode): boolean => isDoor(node) && node.status?.kind === "working";

/** U444: one value as an icon and its number, named for a screen reader and on hover; a missing value hides with its icon. */
const Value = (props: { icon: "memory" | "cpu" | "disk"; name: string; text: string }) => (
  <Show when={props.text !== MISSING}>
    <Tip kind="changing" content={props.name}>
      {(trigger) => (
        <span {...trigger()} class="resource-value">
          <Icon name={props.icon} />
          <span class="resource-num">{props.text}</span>
          <span class="resource-name">{props.name}</span>
        </span>
      )}
    </Tip>
  </Show>
);

const Values = (props: { memory: string; cpu: string; disk: string }) => (
  <>
    <Value icon="memory" name="Resident memory" text={props.memory} />
    <Value icon="cpu" name="CPU of one core" text={props.cpu} />
    <Value icon="disk" name="Worktree on disk" text={props.disk} />
  </>
);

/** U444: the centre's last line, under the Terminal, with the selected Agent's memory, CPU and disk only; none of it is on the Rail. The line stays when empty. */
export const ResourceStrip = () => {
  const { app, events, rail, daemonExit, hasView, hideView } = useConnectedProject();
  const [visible, setVisible] = createSignal(document.visibilityState !== "hidden");

  const own = createMemo(() => {
    const node = rail.nodes.find((candidate) => candidate.id === rail.selected());

    return node?.kind === "agent" || node?.kind === "workstream" && node.attempt !== null ? node.id : null;
  });

  const [result, setResult] = createRestartable<AgentResources | null>(own, null);
  const [failed, setFailed] = createRestartable(own, false);

  const live = createMemo(() => hasView("resources") && visible() && daemonExit() === null && rail.nodes.some((node) => node.id === own() && isRunning(node)));

  const onVisibility = () => setVisible(document.visibilityState !== "hidden");

  makeEventListener(document, "visibilitychange", onVisibility);

  // No call is pending twice at once, and none is made while the strip is not shown; a push that lands mid-call reads once more after it.
  let pending = false;
  let again = false;

  createEffect(() => [own(), live()] as const, ([selected, running]) => {
    if (!running || selected === null) return;

    let current = true;

    const poll = () => {
      if (pending) {
        again = true;

        return;
      }

      pending = true;

      void app
        .rpc("project.resources", { id: selected })
        .then(
          (sampled) => {
            if (!current || untrack(rail.selected) !== selected) return;

            setResult(sampled);
            setFailed(false);
          },
          () => {
            if (current) setFailed(true);
          },
        )
        .finally(() => {
          pending = false;

          if (again && current) {
            again = false;
            poll();
          }
        });
    };

    poll();

    const stop = events.subscribe((event) => {
      if (movedBy(event) === selected && untrack(live)) poll();
    });

    return () => {
      current = false;
      again = false;
      stop();
    };
  });

  const mine = () => result() ?? undefined;

  const loading = () => live() && result() === null && !failed();
  const unmeasured = () => !failed() && (!mine() || [sizeText(mine()?.memory_bytes), cpuText(mine()?.cpu_percent), sizeText(mine()?.disk_bytes)].every(value => value === MISSING));

  return (<>
    <Show when={hasView("resources") && own() !== null}><section class="resource-inspection" aria-label={copy.resources} aria-busy={loading() ? "true" : "false"}>
      <div class="resource-values"><Values memory={sizeText(mine()?.memory_bytes)} cpu={cpuText(mine()?.cpu_percent)} disk={sizeText(mine()?.disk_bytes)} />
        <StateMark text={unmeasured() ? (result() === null && live() ? copy.resourcesLoading : copy.resourcesEmpty) : null} />
      </div>
      <StateMark class="resource-stale" live="off" text={own() !== null && failed() ? copy.notUpdating : null} />
      <button type="button" data-button="quiet" onClick={() => hideView("resources")}>{copy.close}</button>
    </section></Show>
    <div class="resource-strip" aria-live="off">
      <MarkDoneCheck rail={rail} />
      <WorktreeControl />
    </div>
    <span class="resource-agent" />
  </>);
};
