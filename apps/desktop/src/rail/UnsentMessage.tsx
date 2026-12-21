import { Show } from "solid-js";
import type { Kind } from "@contracts/Kind";
import type { Message } from "@contracts/message/Message";
import { KindGlyph } from "../ink/KindGlyph";
import { railAge } from "../shelf/Age";
import { useDisplayNow } from "../state/clock";
import { BusyButton } from "../ui/BusyButton";
import { copy } from "./copy";

/** TG14: the Daemon's words for a typed Message waiting on the user's draft and for one typed and not yet confirmed. */
export const ON_YOUR_DRAFT = "waiting on your draft in the receiver's Terminal";

const TYPED = "typed; waiting for the receiver to start its turn";

const UNCONFIRMED = "typed once, never confirmed";

/** TG15: a Message's mark, from its status and its waiting cause. */
const kindOf = (message: Message): Kind =>
  message.status === "delivered"
    ? "done"
    : message.waiting === TYPED
      ? "working"
      : message.waiting === ON_YOUR_DRAFT
        ? "needs-you"
        : message.waiting === UNCONFIRMED
          ? "error"
          : "blocked";

/** TG15, TG16: one Message in the Rail's unsent popover: its sender, a Resent chip once retyped, its age, its text and why it waits. */
export const UnsentMessage = (props: {
  message: Message;
  from: string;
  onSendNow: () => Promise<void>;
}) => {
  const now = useDisplayNow(() => true);
  const delivered = () => props.message.status === "delivered";

  const onDraft = () =>
    props.message.status === "pending" &&
    props.message.waiting === ON_YOUR_DRAFT;

  return (
    <li
      class={["rail-unsent-message", { "rail-unsent-delivered": delivered() }]}
    >
      <KindGlyph kind={kindOf(props.message)} decorative />
      <div class="rail-unsent-text">
        <div class="rail-unsent-head">
          <span class="rail-unsent-from">{props.from}</span>
          <Show when={props.message.resent && !delivered()}>
            <span class="rail-unsent-resent">{copy.unsentResent}</span>
          </Show>
          <span class="rail-unsent-at">{railAge(props.message.at, now())}</span>
        </div>
        <p class="rail-unsent-body">{props.message.body}</p>
        <div class="rail-unsent-foot">
          <span class="rail-unsent-cause">
            {delivered() ? copy.unsentDelivered : (props.message.waiting ?? "")}
          </span>
          <Show when={onDraft()}>
            <BusyButton
              kind="quiet"
              busyLabel={copy.unsentSending}
              onClick={(event: MouseEvent) => {
                // As on the popover's trigger: the Rail row under it would take the click and focus, closing the popover.
                event.stopPropagation();

                return props.onSendNow();
              }}
            >
              {copy.unsentSendNow}
            </BusyButton>
          </Show>
        </div>
      </div>
    </li>
  );
};
