import { createSignal, Show } from "solid-js";
import { copy } from "./copy";
import { requestFeedback } from "../feedbackRequest";
import { BusyButton } from "../ui/BusyButton";

export type Dismissible = {
  dismiss: () => void;
  recover?: { run: () => void; label?: string | undefined } | undefined;
  dismissIn?: "menu" | undefined;
  blocked?: never;
};

export type Blocked = {
  blocked: true;
  recover?: { run: () => void; label?: string | undefined } | undefined;
  dismiss?: never;
  dismissIn?: never;
};

export type Recovery = Dismissible | Blocked;

export const RecoveryButtons = (props: { dismiss?: (() => void) | undefined; recover?: Recovery["recover"]; dismissIn?: Recovery["dismissIn"]; report?: string | null | false | undefined }) => <>
  <Show when={props.recover}>{recover => <BusyButton kind="quiet" busyLabel={copy.retrying} onMouseDown={event => event.preventDefault()} onClick={() => recover().run()}>{recover().label ?? copy.retry}</BusyButton>}</Show>
  <Show when={props.report}>{text => <button type="button" data-button="quiet" data-report-failure onMouseDown={event => event.preventDefault()} onClick={() => requestFeedback({ kind: "error", text: text() })}>{copy.report}</button>}</Show>
  <Show when={props.dismiss && props.dismissIn !== "menu" ? props.dismiss : undefined}>{dismiss => <button type="button" data-button="quiet" data-dismiss-failure onMouseDown={event => event.preventDefault()} onClick={() => dismiss()()}>{copy.dismissFailure}</button>}</Show>
</>;

export const dismissable = (message: () => string | null | false | undefined) => {
  const [hidden, setHidden] = createSignal<string | null>(null);

  return { message: () => message() && message() !== hidden() ? message() : null, dismiss: () => setHidden(message() || null) };
};
