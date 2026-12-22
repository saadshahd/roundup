import { Icon } from "../ink/Icon";
import { KeyHint } from "../keys/KeyHint";
import { LEADER, leaderKeys } from "../keys/chords";
import { IconButton } from "../ui/IconButton";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";

const pressed = (press: MouseEvent & { currentTarget: HTMLElement }, opening: boolean, toggle: () => void) => {
  const button = press.currentTarget;
  const rail = button.closest(".rail");
  const focused = document.activeElement === button;

  toggle();

  if (focused) requestAnimationFrame(() => rail?.querySelector<HTMLElement>(opening ? ".rail-body .rail-toggle" : ".rail-strip-head .rail-toggle")?.focus());
};

export const RailToggle = (props: { collapsed: boolean; onToggle: () => void }) => {
  const name = () => props.collapsed ? copy.expandRail : copy.collapseRail;
  const expanded = () => props.collapsed ? "false" : "true";

  return (
    <Tip kind="fixed" name={name()} class="" content={<KeyHint chipAfter keys={leaderKeys(LEADER["leader.rail"])}>{name()}</KeyHint>}>
      {(trigger) => <IconButton bare {...trigger({ "aria-expanded": expanded(), onClick: (press: MouseEvent & { currentTarget: HTMLElement }) => pressed(press, props.collapsed, props.onToggle) })} aria-label={name()} class="rail-toggle"><Icon name={props.collapsed ? "panel-left-open" : "panel-left-close"} /></IconButton>}
    </Tip>
  );
};
