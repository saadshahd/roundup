import { merge, omit, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { ariaChord, CHORDS, type ChordName } from "../keys/chords";
import { copy } from "./copy";
import { Icon } from "../ink/Icon";
import { Tip, type TriggerProps } from "./Tip";
import { tipName, type UniversalIcon } from "./universalIcons";
import type { Chord } from "../keys/chords";

const triggerProps = (rest: JSX.ButtonHTMLAttributes<HTMLButtonElement>, chord: () => Parameters<typeof ariaChord>[0], click: JSX.EventHandler<HTMLButtonElement, MouseEvent>) => {
  const merged = merge({ type: "button" as const }, rest, { get "aria-keyshortcuts"() { return ariaChord(chord()); } }, { onClick: click });

  // SAFETY: `rest` holds only button attributes; the same props the trigger spreads onto a button, typed for HTMLElement.
  return merged as TriggerProps;
};

export const IconButton = (props: Omit<JSX.ButtonHTMLAttributes<HTMLButtonElement>, "aria-label"> & { "aria-label": string; action?: ChordName | undefined; chord?: Chord | undefined; icon?: UniversalIcon | undefined; tooltip?: string | undefined; bare?: true; below?: boolean }) => {
  const rest = omit(props, "class", "onClick", "action", "chord", "icon", "tooltip", "bare", "below", "children");

  const click: JSX.EventHandler<HTMLButtonElement, MouseEvent> = (event) => {
    if (props["aria-disabled"] === "true") {
      event.preventDefault();
      event.stopPropagation();

      return;
    }

    const handler = props.onClick;

    if (!handler) return;

    if (0 in handler) handler[0](handler[1], event);
    else handler(event);
  };

  const chord = () => props.chord ?? (props.action && CHORDS[props.action]);

  const name = () => tipName(props.icon, props.tooltip, props["aria-label"]);

  const barePlain = merge({ type: "button" as const }, rest, { onClick: click });

  return <Show when={!props.bare} fallback={<button {...barePlain} data-button="icon" class={`word ${props.class ?? ""}`}>{props.children}</button>}><Tip kind="fixed" below={props.below ?? false} name={props["aria-label"]} text={name()} chord={chord()} disabled={name() === undefined && !chord()}>
    {(trigger) => {
      const merged = triggerProps(rest, chord, click);

      return <button {...trigger(merged)} data-button="icon" class={`word ${props.class ?? ""}`}>{props.children}</button>;
    }}
  </Tip></Show>;
};

export const ExitButton = (props: Omit<JSX.ButtonHTMLAttributes<HTMLButtonElement>, "aria-label" | "children">) =>
  <IconButton {...props} icon="close" aria-label={copy.close}><Icon name="x" /></IconButton>;
