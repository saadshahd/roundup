import { createEffect, createSignal, For, Show } from "solid-js";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { StateMark } from "../ink/StateMark";
import type { Updates } from "../state/updates";
import { copy } from "./copy";

const FIRST = 5;

const MORE = 10;

const dateOf = (iso: string) => new Date(`${iso}T00:00:00Z`).toLocaleDateString(undefined, { month: "short", day: "numeric", timeZone: "UTC" });

/** U10408a: the Stable versions older than the installed one, five rows then ten more per press, each with the button that installs it after a confirm (U10408c). */
export const EarlierVersions = (props: { updates: Updates }) => {
  const [shown, setShown] = createSignal(FIRST);
  const [asked, setAsked] = createSignal<string | null>(null);
  const list = () => props.updates.earlier();
  const busy = () => props.updates.picked() !== null || props.updates.running("roundup");

  createEffect(() => props.updates.facts()?.roundup?.version, () => { void props.updates.readEarlier(); });

  return (
    <div class="settings-field settings-earlier" role="group" aria-label={copy.earlierVersions}>
      <span class="settings-field-caption">{copy.earlierVersions}</span>
      <StateMark text={props.updates.reading() && copy.looking} busy={props.updates.reading()} />
      <Show when={!props.updates.reading() && list()?.length === 0}><span class="settings-hint">{copy.noEarlierVersions}</span></Show>
      <For each={list()?.slice(0, shown())}>{row => (
        <div class="settings-update" role="group" aria-label={copy.updateName(copy.roundup, row.version)}>
          <span class="settings-field-caption">{copy.updateName(copy.roundup, row.version)}</span>
          <span class="settings-hint">{row.dataNewer ? copy.dataNewer : dateOf(row.date)}</span>
          <Show when={!row.dataNewer}>
            <BusyButton class="settings-update-button" kind="quiet" busyLabel={copy.updating} busy={props.updates.picked() === row.version} disabled={busy() && props.updates.picked() !== row.version} onClick={() => setAsked(row.version)}>{copy.install}</BusyButton>
          </Show>
          <Show when={props.updates.picked() === row.version}><StateMark text={copy.updateProgress(props.updates.progress())} busy /></Show>
        </div>
      )}</For>
      <Show when={(list()?.length ?? 0) > shown()}><BusyButton kind="quiet" busyLabel={copy.looking} onClick={() => setShown(count => count + MORE)}>{copy.showMore}</BusyButton></Show>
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
