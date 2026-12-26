import { Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Collapsible } from "../ui/Collapsible";
import { copy } from "./copy";
import { Icon } from "./Icon";
import { createCut } from "./Tip";
import { Tip } from "../ui/Tip";
import "./failureLine.css";

export const ErrorLine = (props: { message: string; content?: JSX.Element; notice?: boolean | undefined; details?: string | null | undefined; live?: "off" | undefined; below?: boolean; plain?: boolean }) => {
  const [ref, cut] = createCut(() => props.message);

  return (
    <>
    <Tip kind="changing" content={props.message} cut={cut} below={props.below ?? false}>
      {(trigger) => (
        <p {...trigger({ ref })} style={{ width: "fit-content", "max-width": "100%" }} class="ink" data-kind={props.notice ? "notice" : "error"} role={props.notice ? "status" : "alert"} aria-live={props.live} aria-label={props.message} tabindex={cut() ? 0 : undefined}>
          {!props.notice && !props.plain && <Icon name="x" />}{props.content ?? (props.message.split(/\r\n|[\r\n]/, 1)[0] ?? "")}
        </p>
      )}
    </Tip>
    <Show when={props.details}>{details => <Collapsible.Root class="failure-details"><Collapsible.Trigger data-button="quiet" class="failure-details-trigger">{copy.details}</Collapsible.Trigger><Collapsible.Content><pre class="failure-details-text">{details()}</pre></Collapsible.Content></Collapsible.Root>}</Show>
    </>
  );
};
