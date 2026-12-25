import { Show, createSignal } from "solid-js";
import type { Message } from "@contracts/message/Message";
import type { App } from "../app/seam";
import { Icon } from "../ink/Icon";
import { railAge } from "../shelf/Age";
import { useDisplayNow } from "../state/clock";
import { CopyButton } from "../ui/CopyButton";
import { copy } from "./copy";

export const UnsentMessage = (props: {
  app: Pick<App, "writeClipboardText">;
  message: Message;
  from: string;
  copyable: boolean;
  onCopyFailure: (error: Error) => void;
}) => {
  const now = useDisplayNow(() => true);
  const [whole, setWhole] = createSignal(false);

  return (
    <li class="rail-unsent-message">
      <div class="rail-unsent-head">
        <span class="rail-unsent-from">{props.from}</span>
        <Show when={props.copyable}>
          <CopyButton
            data-button="icon"
            aria-label={copy.unsentCopy(props.from)}
            app={props.app}
            text={props.message.body}
            onFailure={props.onCopyFailure}
          >
            <Icon name="copy" />
          </CopyButton>
        </Show>
        <span class="rail-unsent-at">{railAge(props.message.at, now())}</span>
      </div>
      <button
        type="button"
        class="rail-unsent-body"
        aria-expanded={whole() ? "true" : "false"}
        onClick={() => setWhole((shown) => !shown)}
      >
        {props.message.body}
      </button>
    </li>
  );
};
