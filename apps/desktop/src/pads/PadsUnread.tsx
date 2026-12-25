import { Icon } from "../ink/Icon";
import { BusyButton } from "../ui/BusyButton";
import { copy } from "./copy";

export const PadsUnread = (props: { text: string; retry: () => Promise<void> }) => (
  <p class="pads-line pads-refused" role="status">
    <Icon name="warning" />
    <span class="pads-line-text">{props.text}</span>
    <BusyButton kind="quiet" busyLabel={copy.retrying} onClick={() => props.retry()}>{copy.retry}</BusyButton>
  </p>
);
