import { createEffect, createSignal, For, Show } from "solid-js";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { StateMark } from "../ink/StateMark";
import type { Updates } from "../state/updates";
import { copy } from "./copy";
import { progressLine } from "./UpdateRow";

const FIRST = 5;

const MORE = 10;

export const EarlierVersions = (props: { updates: Updates }) => {
  const [shown, setShown] = createSignal(FIRST);
  const [asked, setAsked] = createSignal<string | null>(null);
  const list = () => props.updates.earlier();
  const busy = () => props.updates.picked() !== null || props.updates.running("roundup");

  const dev = () => props.updates.facts()?.roundup?.version.includes("-dev.") ?? false;

  createEffect(() => props.updates.facts()?.roundup?.version, () => { void props.updates.readEarlier(); });

  return (
    <div class="settings-earlier" role="group" aria-label={copy.earlierVersions}>
      <div class="settings-field settings-field-stacked settings-earlier-heading">
        <span class="settings-field-caption">{copy.earlierVersions}</span>
        <Show when={props.updates.reading()}><StateMark text={copy.looking} busy /></Show>
        <Show when={!props.updates.reading() && !props.updates.earlierFailed() && list()?.length === 0}><span class="settings-hint">{dev() ? copy.devKeepsNewest : copy.noEarlierVersions}</span></Show>
      </div>
      <For each={props.updates.reading() ? [] : list()?.slice(0, shown())}>{row => (
        <div class="settings-field settings-update" role="group" aria-label={copy.updateName(copy.roundup, row.version)}>
          <span class="settings-field-caption">{copy.updateName(copy.roundup, row.version)}</span>
          <span class="settings-hint">{row.dataNewer ? copy.dataNewer : copy.earlierDate(row.date)}</span>
          <Show when={!row.dataNewer}>
            <BusyButton class="settings-update-button" kind="quiet" busyLabel={copy.updating} busy={props.updates.picked() === row.version} disabled={busy() && props.updates.picked() !== row.version} onClick={() => setAsked(row.version)}>{copy.install}</BusyButton>
          </Show>
          <Show when={props.updates.picked() === row.version}><StateMark text={progressLine(props.updates.progress())} busy /></Show>
        </div>
      )}</For>
      <Show when={(list()?.length ?? 0) > shown()}><button type="button" data-button="quiet" class="settings-earlier-more" onClick={() => setShown(count => count + MORE)}>{copy.showMore}</button></Show>
      <Dialog.Root open={asked() !== null} onOpenChange={details => { if (!details.open) setAsked(null); }}>
        <Dialog.Content class="app-dialog-form">
          <Dialog.Title>{copy.goBackTitle(asked() ?? "")}</Dialog.Title>
          <Dialog.Description>{copy.goBackBody}</Dialog.Description>
          <div class="app-dialog-actions">
            <Dialog.CloseTrigger type="button" data-button="quiet">{copy.cancel}</Dialog.CloseTrigger>
            <BusyButton kind="primary" busyLabel={copy.updating} onClick={() => { const version = asked(); setAsked(null);

 if (version) void props.updates.pick(version); }}>{copy.goBack}</BusyButton>
          </div>
        </Dialog.Content>
      </Dialog.Root>
    </div>
  );
};
