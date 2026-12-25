import { For, Show, createEffect, createMemo, createSignal, flush } from "solid-js";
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

type Named = Wait & { kind: Exclude<Wait["kind"], "shell" | "background_agents"> };

const ICONS = { wake: "clock", ask: "arrow-left-right", todo_blocker: "circle" } as const satisfies Record<Named["kind"], IconName>;

const MORE = /^(.*) \+(\d+)$/;

const partsOf = (wait: Wait) => {
  const match = wait.kind === "wake" ? MORE.exec(wait.name) : null;

  return { name: match?.[1] ?? wait.name, more: match ? Number(match[2]) : 0 };
};

const tipOf = (wait: Named): string => {
  const { name, more } = partsOf(wait);

  return { wake: copy.wakeTip(name, more), ask: copy.askTip(name), todo_blocker: copy.blockedTip(wait.name) }[wait.kind];
};

type Line = { key: string; waits: readonly Wait[]; tip: string; icon: IconName; name: string; more: number };

const isNamed = (wait: Wait): wait is Named => wait.kind !== "shell" && wait.kind !== "background_agents";

const namedLines = (waits: readonly Wait[]): readonly Line[] =>
  [...Map.groupBy(waits.filter(isNamed), wait => wait.name)].flatMap(([key, same]) =>
    same.slice(0, 1).map(first => ({ key, waits: same, tip: [...new Set(same.map(tipOf))].join(copy.comma), icon: ICONS[first.kind], ...partsOf(first) })));

const ownWork = (waits: readonly Wait[]): string => {
  const shells = waits.filter(wait => wait.kind === "shell").length;

  return [...(shells ? [copy.shells(shells)] : []), ...waits.flatMap(wait => wait.kind === "background_agents" ? [wait.name] : [])].join(copy.comma);
};

const endableOf = (line: Line) => line.waits.filter(wait => wait.endable);

const WaitIcon = (props: { icon: IconName; tip: string }) =>
  <Tip kind="changing" text={props.tip} class="wait-tip">{trigger => <span {...trigger()} class="wait-icon" role="img" aria-label={props.tip}><Icon name={props.icon} /></span>}</Tip>;

const WaitStop = (props: { line: Line; onStop: () => void; own?: true }) =>
  <IconButton aria-label={copy.stopWaiting(props.line.name)} class="wait-stop" data-wait-stop={props.line.key} {...(props.own ? ownKeys : {})} onClick={click => { click.stopPropagation(); props.onStop(); }}><Icon name="unlink" /></IconButton>;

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

  const lines = createMemo(() => namedLines(all()));
  const work = createMemo(() => ownWork(all()));
  const count = createMemo(() => lines().length);
  const inline = createMemo(() => count() === 1 && !open());
  const chip = createMemo(() => count() >= 2 || open());
  const quiet = createMemo(() => count() === 0 && !open() ? work() : "");
  const [kept, setKept] = createSignal<readonly Line[]>([]);

  const shown = createMemo(() => [...kept().map(line => ({ line: lines().find(each => each.key === line.key) ?? line, live: lines().some(each => each.key === line.key) })),
    ...lines().filter(line => !kept().some(each => each.key === line.key)).map(line => ({ line, live: true }))]);

  createEffect(() => open() ? lines() : null, now => { setKept(before => now ? [...before, ...now.filter(line => !before.some(each => each.key === line.key))] : []); });
  const stops = () => [...(content?.querySelectorAll<HTMLElement>("[data-wait-stop]") ?? [])];

  const say = (text: string) => {
    if (open()) setHeader(text);
    else args.onFailure(text);
  };

  const end = async (id: string, waits: readonly string[]): Promise<Outcome> => {
    const lift = connected.rail.draw(tree => tree.map(node => node.id === id && isDoor(node) ? { ...node, waits: node.waits.filter(each => !waits.includes(each.id)) } : node));

    try {
      const ended = await Promise.all(waits.map(wait => connected.app.rpc("agent.wait_end", { id, wait })));

      await connected.rail.refresh();

      return { kind: "ended", alreadyEnded: ended.every(each => each.already_ended) };
    } catch (error) {
      return { kind: "failed", cause: error instanceof Error ? plainFailure(error) : String(error) };
    } finally {
      lift();
    }
  };

  const stop = async (line: Line) => {
    const inPopover = open();
    const buttons = stops();
    const at = buttons.findIndex(button => button.dataset.waitStop === line.key);
    const next = buttons[at + 1] ?? buttons[at - 1];

    setHeader(null);

    const outcome = end(args.node().id, endableOf(line).map(wait => wait.id));

    flush();

    if (!inPopover) args.focusRow();
    else if (count() === 0) { dismiss?.(); setOpen(false); args.focusRow(); }
    else (next && next.isConnected ? next : content)?.focus();

    const result = await outcome;

    if (result.kind === "failed") say(copy.failed(copy.stopWaiting(line.name), result.cause));
    else if (result.alreadyEnded) say(copy.alreadyEnded(line.name));
  };

  const arrows = (press: KeyboardEvent) => {
    if (press.key !== "Escape") press.stopPropagation();

    if (press.key !== "ArrowDown" && press.key !== "ArrowUp") return;

    const buttons = stops();
    const at = buttons.findIndex(button => button === document.activeElement);

    if (buttons.length === 0) return;
    press.preventDefault();
    buttons[(at + (press.key === "ArrowDown" ? 1 : -1) + buttons.length) % buttons.length]?.focus();
  };

  const Inline = () => <Show when={inline() ? lines()[0] : undefined}>{line =>
    <span class="row-wait"><WaitIcon icon={line().icon} tip={[line().tip, ...(work() ? [copy.alsoRuns(work())] : [])].join(copy.comma)} /><span class="row-wait-name">{line().name}</span></span>}</Show>;

  const oneEndable = () => {
    const line = inline() ? lines()[0] : undefined;

    return line && endableOf(line).length > 0 ? line : undefined;
  };

  const InlineStop = () => <Show when={oneEndable()}>{line => <WaitStop own line={line()} onStop={() => { void stop(line()); }} />}</Show>;

  const Chip = () => <><Show when={quiet()}>{text => <span class="action-slot" data-slot="work"><WaitIcon icon="hourglass" tip={copy.runs(text())} /></span>}</Show><Show when={chip()}>
    <span class="action-slot" data-slot="waits">
      <Popover.Root open={open()} onOpenChange={details => { setOpen(details.open);

 if (!details.open) { setHeader(null);

 if (count() < 2) args.focusRow(); } }}
        initialFocusEl={() => stops()[0] ?? content} finalFocusEl={() => trigger}>
        <Popover.Trigger render={attributes => <button {...attributes} {...ownKeys} ref={(element: HTMLElement) => { trigger = element; }} type="button" data-button="quiet" class="waits-chip" aria-label={copy.waitsChip(count())}
          onClick={(event: MouseEvent) => { event.stopPropagation(); attributes.onClick?.(event); }}><Icon name="hourglass" /><Show when={count()}><span class="waits-count">{count()}</span></Show></button>} />
        <Popover.Content aria-label={copy.waitsPopover(args.node().name)} class="rail-waits" tabindex="-1" ref={(element: HTMLElement) => { content = element; }} onKeyDown={arrows}>
          <ul class="rail-waits-list">
            <For each={shown()} keyed={each => each.line.key}>{each => <li class="rail-wait-line" data-ended={each().live ? undefined : ""}>
              <WaitIcon icon={each().line.icon} tip={each().live ? each().line.tip : copy.waitEnded} /><span class="rail-wait-name">{each().line.name}</span><Show when={each().line.more > 0}><span class="rail-wait-more">{copy.waitMore(each().line.more)}</span></Show>
              <Show when={each().live && endableOf(each().line).length > 0}><WaitStop line={each().line} onStop={() => { void stop(each().line); }} /></Show>
              <Show when={!each().live}><span class="rail-wait-ended">{copy.waitEnded}</span></Show>
            </li>}</For>
          </ul>
          <Show when={work()}>{text => <p class="rail-waits-work">{text()}</p>}</Show>
          <Notice />
        </Popover.Content>
      </Popover.Root>
    </span>
  </Show></>;

  return { inline, Inline, InlineStop, Chip, any: () => oneEndable() !== undefined };
};
