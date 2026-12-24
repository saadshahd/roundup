import { createEffect, createSignal, For, Show, untrack } from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { quietEnd, quiets, type Loader, type Overload, type Quiet } from "../state/overload";
import { Icon, type IconName } from "../ink/Icon";
import { KIND_ICON } from "../ink/kindIcon";
import { IconButton } from "../ui/IconButton";
import { Menu } from "../ui/Menu";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";

const choices: readonly { quiet: Quiet; icon: IconName; label: string }[] = [
  { quiet: "clears", icon: "check", label: copy.overloadUntilClear },
  { quiet: "hour", icon: "clock", label: copy.overloadHour },
  { quiet: "morning", icon: "calendar-clock", label: copy.overloadMorning },
];

type Shown = { overload: Overload; at: number };

const until = (quiet: Quiet, from: number): string | null => quiet === "clears" ? null : copy.overloadEnds(quietEnd(quiet, from));

const rowOf = (loader: Loader) => `agent:${loader.project}:${loader.id}`;

const Card = (props: Shown) => {
  const { project } = useConnectedProject();
  const elsewhere = (loader: Loader) => loader.project === project.path ? null : loader.projectName;

  return <>
    <div class="overload-head">
      <h2>{copy.overloaded}</h2>
      <p>{copy.overloadWhy(props.overload.times)}</p>
    </div>
    <Menu.Group>
      <Menu.GroupLabel>{props.overload.loaders.length > 0 ? copy.overloadAgents : copy.overloadNoAgent}</Menu.GroupLabel>
      <For each={props.overload.loaders}>{loader => <Menu.Item value={rowOf(loader)} aria-label={copy.overloadGo(loader.name, elsewhere(loader), loader.cores)}>
        <Icon name={KIND_ICON.agent} />
        <span class="overload-name"><span class="overload-agent">{loader.name}</span><Show when={elsewhere(loader)}>{name => <span class="overload-project">{name()}</span>}</Show></span>
        <span class="overload-end">{copy.overloadCores(loader.cores)}</span>
      </Menu.Item>}</For>
    </Menu.Group>
    <Menu.Separator />
    <Menu.Group>
      <Menu.GroupLabel>{copy.overloadDismiss}</Menu.GroupLabel>
      <For each={choices}>{choice => <Menu.Item value={choice.quiet}>
        <Icon name={choice.icon} />{choice.label}<Show when={until(choice.quiet, props.at)}>{at => <span class="overload-end">{at()}</span>}</Show>
      </Menu.Item>}</For>
    </Menu.Group>
  </>;
};

export const OverloadNotice = (props: { side: "top" | "right"; after: () => HTMLElement | null | undefined }) => {
  const { project, rail, routing } = useConnectedProject();
  const overload = () => routing?.overload?.() ?? null;
  const [shown, setShown] = createSignal<Shown | null>(null);
  let trigger: HTMLButtonElement | undefined;

  const open = () => {
    const now = overload();

    return now && { overload: now, at: Date.now() };
  };

  const go = (loader: Loader) => {
    if (loader.project === project.path) rail.select(loader.id, "open");
    else routing?.show?.(loader.project, loader.id);
  };

  createEffect(() => ({ gone: overload() === null, focused: trigger !== undefined && document.activeElement === trigger }), ({ gone, focused }) => {
    if (!gone) return;

    setShown(null);

    if (focused) props.after()?.focus();
  });

  const run = (value: string) => {
    const card = untrack(shown);
    const loader = card?.overload.loaders.find(each => rowOf(each) === value);

    if (loader) return go(loader);

    const chosen = choices.find(each => each.quiet === value);

    if (card && chosen) void quiets(chosen.quiet, card.at).then(() => props.after()?.focus());
  };

  return <Show when={overload() !== null}>
    <Menu.Root open={shown() !== null} onOpenChange={change => setShown(change.open ? open() : null)} onAction={run} finalFocusEl={() => trigger?.isConnected ? trigger : props.after()}>
      <Tip kind="changing" text={copy.overloaded} disabled={shown() !== null}>{tip => <Menu.Trigger ref={(element: HTMLButtonElement) => { trigger = element; }} class="overload-mark" render={menu => <IconButton bare {...tip(menu)} aria-label={copy.overloaded}><Icon name="warning" /></IconButton>} />}</Tip>
      <Menu.Content side={props.side} align="end" aria-label={copy.overloaded} class="overload-card"><Show when={shown()}>{card => <Card {...card()} />}</Show></Menu.Content>
    </Menu.Root>
  </Show>;
};
