// fallow-ignore-file duplicate-export -- RowActions belongs to InboxRow; rail/RowIcons has a different directly imported action contract.
import { createUniqueId, Show } from "solid-js";
import type { DoorNode } from "../state/doorNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { nameOf } from "../bubbles/places";
import { statusText } from "../terminal/programStatus";
import { copy } from "./copy";
import { createMessageToast } from "../ink/messageToast";
import { KindGlyph } from "../ink/KindGlyph";
import { FailureLine } from "../ink/FailureLine";
import { Collapsible } from "../ui/Collapsible";
import { TargetText } from "../terminal/TargetText";
import { useConnectedProject } from "../state/connectedProject";

export type AgentRow = { key: string; arrived: boolean } & ({ node: DoorNode; terminal?: undefined } | { terminal: TerminalInfo; node?: undefined });

export type RowActions = {
  retry(row: AgentRow): void;
  open(row: AgentRow): void;
  busy(row: AgentRow): boolean;
  failure(row: AgentRow): string | null;
  dismiss(row: AgentRow): void;
};

export const InboxRow = (props: { rolled?: boolean; row: AgentRow; open: boolean; selected: boolean; toggle(): void; actions: RowActions; head(element: HTMLElement): void }) => {
  const { project, rail } = useConnectedProject();
  const name = createUniqueId();
  const node = () => props.row.node;
  const terminal = () => props.row.terminal;
  const status = () => node()?.status ?? terminal()?.status ?? null;
  const entryName = () => node()?.name ?? (terminal() ? nameOf(terminal()!) : "");
  const item = () => node() ? node()!.id + ":" + node()!.attempt + ":" + node()!.status_revision : `terminal:${terminal()!.id}:${terminal()!.status?.since}`;
  const step = () => terminal() ? statusText(terminal()!.status!) : node()!.status?.label;
  const failure = () => props.actions.failure(props.row);

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => props.actions.dismiss(props.row) });

  const act = (label: string, click: () => void, primary = false) =>
    <button type="button" data-button={primary ? "primary" : "quiet"} class="word" aria-describedby={name} disabled={props.actions.busy(props.row)} onClick={click}>{label}</button>;

  return <li class="inbox-item" data-row={props.row.key} data-arrived={props.row.arrived ? "" : undefined}>
    <Collapsible.Root open={props.open} onOpenChange={props.toggle}>
      <div class="inbox-head">
        <Collapsible.Trigger data-button="quiet" class="inbox-row" data-selected={String(props.selected)} data-rolled={props.rolled ? "" : undefined} data-overview-item={item()} ref={props.head}>
          <KindGlyph kind={status()?.kind ?? "idle"} />
          <span id={name} class="inbox-row-name">{entryName()}</span>
          <Show when={props.rolled}><span class="inbox-row-line">{step()}</span></Show>
        </Collapsible.Trigger>
        <div class="inbox-actions">
          <Show when={node()?.status?.kind === "error" && node()!.can_resume} fallback={act(copy.inboxOpen, () => props.actions.open(props.row))}>
            {act(copy.retry, () => props.actions.retry(props.row))}
          </Show>
        </div>
      </div>
      <FailureLine status={node()?.status} class="inbox-failure" dismiss={() => { const each = node();

        if (each) rail.dismiss(each); }} />
      <Collapsible.Content>
        <div class="inbox-body">
          <p class="inbox-step"><Show when={node()}><span class="light">{copy.inboxLastStep}</span> </Show><TargetText objectLinks text={step() ?? ""} base={node()?.worktree?.path ?? project.path} /></p>
        </div>
      </Collapsible.Content>
    </Collapsible.Root>
  </li>;
};
