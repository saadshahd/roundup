import { Show } from "solid-js";
import { Icon, type IconName } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";

export type LineAction = { label: string; icon: IconName; busy?: boolean | undefined; run: () => void };

export const PaneLine = (props: { text: string | null | undefined; action?: LineAction | undefined }) => <Show when={props.text}>{text => <div class="pane-line">
  <p role="status">{text()}</p>
  <Show when={props.action}>{action => <IconButton aria-label={action().label} aria-disabled={action().busy ? "true" : undefined} onClick={() => { if (!action().busy) action().run(); }}><Icon name={action().icon} /></IconButton>}</Show>
</div>}</Show>;
