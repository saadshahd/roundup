import "./BusyButton.css";
import { omit, Show } from "solid-js";
import type { ComponentProps } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Button } from "@ui-sdk/solid/button";
import { tipName, type UniversalIcon } from "./universalIcons";
import { Tip, type OwnTriggerProps, type Trigger } from "./Tip";

type Kind = "primary" | "quiet" | "add" | "row-action" | "icon" | null;

type Click = NonNullable<ComponentProps<typeof Button>["onClick"]>;

type Props = Omit<ComponentProps<typeof Button>, "render" | "children" | "type" | "style" | "onClick" | "focusableWhenDisabled" | "pendingAnnouncement"> & {
  kind: Kind;
  children: JSX.Element;
  busyLabel: string;
  onClick?: Click | undefined;
  busy?: boolean | undefined;
  type?: "button" | "submit" | undefined;
  icon?: UniversalIcon | undefined;
};

const Busy = (props: Props & { tip?: Trigger }): JSX.Element => {
  const rest = omit(props, "kind", "children", "busyLabel", "busy", "disabled", "type", "onClick", "tip", "icon");
  const icon = () => props.kind === "icon";

  return <Button
    {...rest}
    type={props.type ?? "button"}
    data-button={props.kind ?? undefined}
    disabled={props.disabled === true || props.busy === true}
    focusableWhenDisabled
    pendingAnnouncement={props.busyLabel}
    onClick={(event, details) => {
      const click = props.onClick;

      if (!click) return undefined;

      return "0" in click ? click[0](click[1], event, details) : click(event, details);
    }}
    render={(attrs, state) => {
      const busy = () => state.pending || props.busy === true;

      // SAFETY: ui-sdk's attributes for this button; the Tooltip trigger runs its handlers after them and keeps both refs.
      return <button {...(props.tip ? props.tip(attrs as OwnTriggerProps) : attrs)} data-busy-button="" data-busy-label={icon() ? undefined : props.busyLabel} aria-busy={busy() ? "true" : undefined}>
        <span class="busy-idle">{props.children}</span>
        <Show when={busy()}><span class="busy-work" aria-hidden="true"><span class="busy-mark" /><Show when={!icon()}>{props.busyLabel}</Show></span></Show>
      </button>;
    }}
  />;
};

export const BusyButton = (props: Props): JSX.Element => <Show when={props.kind === "icon"} fallback={<Busy {...props} />}>
  <Tip kind="fixed" name={props["aria-label"] || ""} text={tipName(props.icon, undefined, props["aria-label"] || undefined)} disabled={props.icon !== undefined}>{trigger => <Busy {...props} tip={trigger} />}</Tip>
</Show>;
