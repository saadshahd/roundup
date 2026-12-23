import { Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { ErrorLine } from "./ErrorLine";
import { RecoveryButtons, type Blocked, type Dismissible } from "./recovery";
import "./failureLine.css";

export const DialogFailure = (props: Dismissible & { message: string | null | false | undefined; action?: JSX.Element; notice?: boolean | undefined; report?: false | undefined }) => (
  <Show when={props.message}>{message => <div class="mounted-line">
    <ErrorLine message={message()} notice={props.notice} />
    {props.action}
    <RecoveryButtons recover={props.recover} dismiss={props.dismiss} report={!props.notice && props.report !== false && message()} />
  </div>}</Show>
);

export const StatusNote = (props: { text: string | null | false | undefined; label?: string; icon?: JSX.Element; busy?: boolean; class?: string; live?: "off" | "polite"; content?: JSX.Element }) => (
  <Show when={props.text}>{text => <p aria-live={props.live} aria-atomic={props.live === "polite" ? "true" : undefined} class={`ink mounted-line${props.class ? ` ${props.class}` : ""}`} role="status" aria-label={props.label} aria-busy={props.busy ? "true" : undefined}>{props.icon}{props.content ?? text()}</p>}</Show>
);

export const MountedStatus = (props: { when: boolean; class: string; children: JSX.Element }) => (
  <Show when={props.when}><div class={`mounted-line ${props.class}`} role="status">{props.children}</div></Show>
);

export const BlockedFailure = (props: Pick<Blocked, "recover"> & { message: string | null | false | undefined; content?: JSX.Element }) => (
  <Show when={props.message}>{message => <div class="mounted-line">
    <ErrorLine message={message()} content={props.content} />
    <RecoveryButtons recover={props.recover} report={message()} />
  </div>}</Show>
);
