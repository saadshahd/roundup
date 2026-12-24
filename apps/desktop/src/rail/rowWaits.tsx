import { For, Show, createMemo, createSignal, flush } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import type { Wait } from "@contracts/agent/Wait";
import { useConnectedProject } from "../state/connectedProject";
import { isDoor } from "../state/doorNode";
import { plainFailure } from "../app/refusalCopy";
import { Icon, type IconName } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { Popover } from "../ui/Popover";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";
import { ownKeys } from "./rows";

const NONE: readonly Wait[] = [];

type Outcome = { kind: "ended"; alreadyEnded: boolean } | { kind: "failed"; cause: string };

const ICONS: Record<Wait["kind"], IconName> = { wake: "clock", ask: "arrow-left-right", shell: "terminal", background_agents: "bot", todo_blocker: "circle" };

const MORE = /^(.*) \+(\d+)$/;

const partsOf = (wait: Wait) => {
  const match = wait.kind === "wake" ? MORE.exec(wait.name) : null;

  return { name: match?.[1] ?? wait.name, more: match ? Number(match[2]) : 0 };
};

const tipOf = (wait: Wait): string => {
  const { name, more } = partsOf(wait);

  return { wake: copy.wakeTip(name, more), ask: copy.askTip(name), shell: wait.command ?? wait.name, background_agents: wait.name, todo_blocker: copy.blockedTip(wait.name) }[wait.kind];
};

const WaitIcon = (props: { wait: Wait }) =>
  <Tip kind="changing" text={tipOf(props.wait)}>{trigger => <span {...trigger()} class="wait-icon" role="img" aria-label={tipOf(props.wait)}><Icon name={ICONS[props.wait.kind]} /></span>}</Tip>;

export const WaitStop = (props: { wait: Wait; onStop: () => void; own?: true }) =>
  <IconButton aria-label={copy.stopWaiting(partsOf(props.wait).name)} class="wait-stop" data-wait-stop={props.wait.id} {...(props.own ? ownKeys : {})} onClick={click => { click.stopPropagation(); props.onStop(); }}><Icon name="unlink" /></IconButton>;

export const createRowWaits = (args: { node: () => RailNode; focusRow: () => void; onFailure: (message: string) => void }) => {
  const connected = useConnectedProject();
  const [open, setOpen] = createSignal(false);
  const [header, setHeader] = createSignal<string | null>(null);
  let content: HTMLElement | undefined;
  let trigger: HTMLElement | undefined;
  let dismiss: (() => void) | undefined;

  const Notice = () => {
    dismiss = Popover.dismiss();

    return <Show when={header()}>{text => <p class="rail-waits-header" role="status">{text()}</p>}</Show>;
  };

  const all = createMemo((): readonly Wait[] => {
    const node = args.node();

    return isDoor(node) ? node.waits : NONE;
  });

  const count = createMemo(() => all().length);
  const inline = createMemo(() => count() === 1 && !open());
  const chip = createMemo(() => count() >= 2 || open());
  const stops = () => [...(content?.querySelectorAll<HTMLElement>("[data-wait-stop]") ?? [])];

  const say = (text: string) => {
    if (open()) setHeader(text);
    else args.onFailure(text);
  };

  const end = async (id: string, wait: string): Promise<Outcome> => {
    const lift = connected.rail.draw(tree => tree.map(node => node.id === id && isDoor(node) ? { ...node, waits: node.waits.filter(each => each.id !== wait) } : node));

    try {
      const ended = await connected.app.rpc("agent.wait_end", { id, wait });

      await connected.rail.refresh();

      return { kind: "ended", alreadyEnded: ended.already_ended };
    } catch (error) {
      return { kind: "failed", cause: error instanceof Error ? plainFailure(error) : String(error) };
    } finally {
      lift();
    }
  };

  const stop = async (wait: Wait) => {
    const { name } = partsOf(wait);
    const inPopover = open();
    const buttons = stops();
    const at = buttons.findIndex(button => button.dataset.waitStop === wait.id);
    const next = buttons[at + 1] ?? buttons[at - 1];

    setHeader(null);

    const outcome = end(args.node().id, wait.id);

    flush();

    if (!inPopover) args.focusRow();
    else if (count() === 0) { dismiss?.(); setOpen(false); args.focusRow(); }
    else (next && next.isConnected ? next : content)?.focus();

    const result = await outcome;

    if (result.kind === "failed") say(copy.failed(copy.stopWaiting(name), result.cause));
    else if (result.alreadyEnded) say(copy.alreadyEnded(name));
  };

  const arrows = (press: KeyboardEvent) => {
    if (press.key !== "ArrowDown" && press.key !== "ArrowUp") return;

    const buttons = stops();
    const at = buttons.findIndex(button => button === document.activeElement);

    if (buttons.length === 0) return;
    press.preventDefault();
    buttons[(at + (press.key === "ArrowDown" ? 1 : -1) + buttons.length) % buttons.length]?.focus();
  };

  const Inline = () => <Show when={inline() ? all()[0] : undefined}>{wait =>
    <span class="row-wait"><WaitIcon wait={wait()} /><span class="row-wait-name">{partsOf(wait()).name}</span></span>}</Show>;

  const InlineStop = () => <Show when={inline() && all()[0]?.endable ? all()[0] : undefined}>{wait => <WaitStop own wait={wait()} onStop={() => { void stop(wait()); }} />}</Show>;

  const Chip = () => <Show when={chip()}>
    <span class="action-slot" data-slot="waits">
      <Popover.Root open={open()} onOpenChange={details => { setOpen(details.open);

 if (!details.open) { setHeader(null);

 if (count() < 2) args.focusRow(); } }}
        initialFocusEl={() => stops()[0] ?? content} finalFocusEl={() => trigger}>
        <Popover.Trigger render={attributes => <button {...attributes} ref={(element: HTMLElement) => { trigger = element; }} type="button" data-button="quiet" class="waits-chip" aria-label={copy.waitsChip(count())}
          onClick={(event: MouseEvent) => { event.stopPropagation(); attributes.onClick?.(event); }}><Icon name="hourglass" /><span class="waits-count">{count()}</span></button>} />
        <Popover.Content aria-label={copy.waitsPopover(args.node().name)} class="rail-waits" tabindex="-1" ref={(element: HTMLElement) => { content = element; }} onKeyDown={arrows}>
          <Notice />
          <ul class="rail-waits-list">
            <For each={all()}>{wait => {
              const parts = partsOf(wait);

              return <li class="rail-wait-line">
                <WaitIcon wait={wait} /><span class="rail-wait-name">{parts.name}</span><Show when={parts.more > 0}><span class="rail-wait-more">{copy.waitMore(parts.more)}</span></Show>
                <Show when={wait.endable}><WaitStop wait={wait} onStop={() => { void stop(wait); }} /></Show>
              </li>;
            }}</For>
          </ul>
        </Popover.Content>
      </Popover.Root>
    </span>
  </Show>;

  return { inline, Inline, InlineStop, Chip, any: () => inline() && all()[0]?.endable === true };
};
