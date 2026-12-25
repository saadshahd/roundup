import { createMemo, Show } from "solid-js";
import { MARKS } from "../header/tab";
import { Icon } from "../ink/Icon";
import { KeyHint } from "../keys/KeyHint";
import { LEADER, leaderKeys } from "../keys/chords";
import { activationSource } from "../keys/registry";
import type { ActivationSource } from "../keys/registry";
import { usePadList } from "../pads/padList";
import { IconButton } from "../ui/IconButton";
import { Tip, type TipKind } from "../ui/Tip";
import { copy } from "./copy";
import type { ShelfFrame, ShelfTab } from "./frame";

type ShelfToggleProps = { frame: Pick<ShelfFrame, "open">; onToggle: (source: ActivationSource) => void; needs?: number };

export const ShelfToggle = (props: ShelfToggleProps) => {
  const needs = () => props.frame.open() ? 0 : props.needs ?? 0;
  const name = () => props.frame.open() ? copy.closeShelf : needs() > 0 ? copy.openShelfNeeds(needs()) : copy.openShelf;

  const kind = (): TipKind => needs() > 0 ? { kind: "changing" } : { kind: "fixed", name: name() };

  return (
    <Tip {...kind()} below class="" content={<Show when={!props.frame.open()} fallback={name()}><KeyHint chipAfter keys={leaderKeys(LEADER["leader.shelf"])}>{name()}</KeyHint></Show>}>
      {(trigger) => (
        <IconButton bare {...trigger({ onClick: event => props.onToggle(activationSource(event)) })} aria-expanded={props.frame.open() ? "true" : "false"} aria-label={name()} class="shelf-toggle">
          <Icon name="panel-right" />
          <Show when={needs() > 0}><span class="tab-mark ink" data-tone={MARKS["needs-you"].tone} aria-hidden="true" /></Show>
        </IconButton>
      )}
    </Tip>
  );
};

type PadsShelfToggleProps = Omit<ShelfToggleProps, "needs"> & { frame: { setTab: (tab: ShelfTab) => void }; needs: number };

export const PadsShelfToggle = (props: PadsShelfToggleProps) => {
  const toggle = (source: ActivationSource) => {
    if (!props.frame.open() && props.needs > 0) props.frame.setTab("pads");
    props.onToggle(source);
  };

  return <ShelfToggle frame={props.frame} onToggle={toggle} needs={props.needs} />;
};

export const ProjectShelfToggle = (props: Omit<PadsShelfToggleProps, "needs">) => {
  const list = usePadList();
  const needs = createMemo(() => list.pads().filter(pad => pad.need).length);

  return <PadsShelfToggle {...props} needs={needs()} />;
};
