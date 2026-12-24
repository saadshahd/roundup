import { Show } from "solid-js";
import { OpenItem } from "../drawer/OpenItem";
import { queueFocus } from "../keys/focus";
import { railAge } from "../shelf/Age";
import { useDisplayNow } from "../state/clock";
import { useConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";
import "./removedAgent.css";

export const RemovedAgent = (props: { id: string; said: number | null }) => {
  const { app } = useConnectedProject();
  const now = useDisplayNow(() => true);

  const read = async () => {
    const [agent, message] = await Promise.all([
      app.rpc("search.removedAgent", { id: props.id }),
      props.said === null ? null : app.rpc("message.get", { id: props.said }),
    ]);

    return { agent, message };
  };

  return <OpenItem item={props.id} read={read}>{({ agent, message }) => (
    <article class="removed-agent" tabindex={0} aria-label={agent.name} ref={element => queueFocus(() => element.focus({ preventScroll: true }))}>
      <h1 class="removed-agent-name" dir="auto">{agent.name}</h1>
      <p class="removed-agent-when">{agent.removed_at === undefined ? copy.removed : copy.removedAgo(railAge(agent.removed_at, now()))}</p>
      <p class="removed-agent-words" dir="auto">{agent.ask}</p>
      <Show when={agent.done}>{done => <p class="removed-agent-words" dir="auto">{copy.doneWhen(done())}</p>}</Show>
      <Show when={message}>{said => <><p class="removed-agent-words" aria-hidden="true">{copy.askDivider}</p><p class="removed-agent-words" dir="auto">{said().body}</p></>}</Show>
    </article>
  )}</OpenItem>;
};
