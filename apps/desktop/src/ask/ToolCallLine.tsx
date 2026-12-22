import { CopyButton } from "../ui/CopyButton";
import { createSignal, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { ToolCall } from "@contracts/agent/ToolCall";
import { copy } from "./copy";
import { Collapsible } from "../ui/Collapsible";
import { Tip } from "../ui/Tip";
import { useConnectedProject } from "../state/connectedProject";
import { useDisplayNow } from "../state/clock";

const STATES = { running: copy.toolCallRunning, done: copy.toolCallDone, failed: copy.toolCallFailed } as const;


const elapsed = (ms: number): string => {
  const seconds = Math.max(0, Math.floor(ms / 1000));

  if (seconds === 0 && ms > 0) return copy.toolCallUnderSecond;

  return seconds < 60 ? copy.toolCallSeconds(seconds) : copy.toolCallMinutes(Math.floor(seconds / 60), seconds % 60);
};

const Payload = (props: { label: string; text: string | undefined }): JSX.Element => {
  const { app } = useConnectedProject();
  const [failed, setFailed] = createSignal(false);

  return <section class="call-payload">
    <header class="call-payload-head">
      <h3 class="call-payload-label">{props.label}</h3>
      <Show when={props.text !== undefined}>
        <CopyButton app={app} text={props.text!} class="call-copy" onSuccess={() => setFailed(false)} onFailure={() => setFailed(true)}>{failed() ? copy.toolCallCopyFailed : copy.toolCallCopy}</CopyButton>
      </Show>
    </header>
    <Show when={props.text !== undefined} fallback={<p class="call-none">{copy.toolCallNoResult}</p>}><pre class="call-text">{props.text}</pre></Show>
  </section>;
};

export const ToolCallLine = (props: { name: string; call: ToolCall }): JSX.Element => {
  const { reducedMotion } = useConnectedProject();
  const running = () => props.call.state === "running";
  const now = useDisplayNow(running, true);

  const time = () => elapsed(running() ? now() - props.call.started : props.call.duration_ms ?? 0);
  const label = () => STATES[props.call.state];

  return <Collapsible.Root class="call" data-reduced-motion={reducedMotion() ? "true" : undefined}>
    <Tip kind="changing" text={props.call.summary ?? props.call.tool} disabled={!props.call.summary}>{(trigger, focus) =>
      <div class="overview-entry call-line">
        <Collapsible.Trigger {...focus} class="call-trigger" data-button="quiet" data-feedback="ink" aria-label={[props.name, props.call.tool, props.call.summary, label()].filter(Boolean).join(" ")}>
          <span class="call-chevron" aria-hidden="true" />
          <span class="call-agent">{props.name}</span>
          <span class="call-tool">{props.call.tool}</span>
          <span {...trigger()} class="call-summary">{props.call.summary}</span>
        </Collapsible.Trigger>
        <span class="call-state" data-tone={props.call.state === "failed" ? "red" : undefined}>{label()}</span>
        <span class="call-time">{time()}</span>
      </div>
    }</Tip>
    <Collapsible.Content class="call-fold">
      <Payload label={copy.toolCallArguments} text={props.call.arguments} />
      <Payload label={copy.toolCallResult} text={props.call.result} />
    </Collapsible.Content>
  </Collapsible.Root>;
};
