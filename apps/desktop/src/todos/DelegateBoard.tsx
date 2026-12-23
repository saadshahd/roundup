import type { RailNode } from "@contracts/agent/RailNode";
import { createEffect, createMemo, createSignal, onCleanup, Show, type Accessor } from "solid-js";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { OwnerGroup } from "../shelf/scope";
import { ownersOnRail } from "../shelf/scope";
import { useConnectedProject } from "../state/connectedProject";
import { Switch } from "../ui/Switch";
import { createMessageToast } from "../ink/messageToast";
import { failureOf } from "../app/failureOf";
import { copy } from "./copy";

export const createDelegateBoard = () => {
  const connected = useConnectedProject();
  const agents = createMemo(() => ownersOnRail(connected).filter(owner => owner.actor?.kind === "agent"));

  return {
    digit: (group: OwnerGroup<TodoRow>) => {
      const at = agents().findIndex(owner => owner.id === group.id);

      return at >= 0 && at < 9 ? at + 1 : null;
    },
  };
};

type Workstream = Extract<RailNode, { kind: "workstream" }>;

export const TodoAuto = (props: { home: Accessor<string | null> }) => {
  const connected = useConnectedProject();
  const current = createMemo(() => connected.rail.nodes.find((node): node is Workstream => node.kind === "workstream" && node.id === props.home()));
  const [failure, setFailure] = createSignal<string | null>(null);
  const [pending, setPending] = createSignal(false);
  createEffect(createMemo(() => current()?.id), () => { setFailure(null); });
  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });
  onCleanup(connected.events.subscribe(event => {
    if (event.name === "workstream.updated") {
      if (event.data.id === current()?.id) setFailure(null);
      void connected.rail.refresh();
    }
  }));

  return <Show when={current()}>{node => <div class="todo-auto">
    <Switch description={copy.todoAutoHint} checked={node().auto ?? false} onCheckedChange={auto => {
      if (pending()) return;
      const id = node().id;
      setPending(true);
      void failureOf(() => connected.app.rpc("workstream.setAuto", { id, auto })).then(message => {
        if (current()?.id === id) setFailure(message);
        setPending(false);
      });
    }}>{copy.todoAuto}</Switch>
  </div>}</Show>;
};
