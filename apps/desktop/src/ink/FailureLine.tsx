import { Show } from "solid-js";
import type { Status } from "@contracts/Status";
import { createCut } from "./Tip";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";
import { RecoveryButtons, type Recovery } from "./recovery";
import "./failureLine.css";

export const Line = (props: { label: string; class?: string | undefined }) => {
  const [ref, cut] = createCut(() => props.label);

  return (
    <Tip kind="changing" text={props.label} cut={cut}>
      {trigger => <span {...trigger({ ref })} class={`failure-line ${props.class ?? ""}`} data-failure="">{props.label}</span>}
    </Tip>
  );
};

export const errorCause = (status: Status | null | undefined, dismissed: boolean | undefined) =>
  status?.kind === "error" ? (dismissed ? copy.dismissedFailure(status.label) : status.label) : null;

export const FailureLine = (props: { status: Status | null | undefined; dismissed?: boolean; class?: string } & Recovery) => (
  <Show when={errorCause(props.status, props.dismissed)}>{label => <>
    <Line label={label()} class={`${props.class ?? ""} ${props.dismissed ? "dismissed" : ""}`} />
    <span class="failure-actions"><RecoveryButtons recover={props.recover} dismiss={props.dismiss} dismissIn={props.dismissIn} /></span>
  </>}</Show>
);

export const shownKind = (status: Status | null | undefined, dismissed: boolean): Status["kind"] =>
  status?.kind === "error" && dismissed ? "idle" : status?.kind ?? "idle";
