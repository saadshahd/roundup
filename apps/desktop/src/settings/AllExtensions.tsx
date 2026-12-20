import { createSignal, For, onSettled, Show, untrack } from "solid-js";
import type { AvailableExtension } from "@contracts/extension_install/AvailableExtension";
import type { ExtensionRow } from "@contracts/extension_install/ExtensionRow";
import { answerOf } from "../app/seam";
import { failureOf } from "../app/failureOf";
import { BusyButton } from "../ui/BusyButton";
import { SettingsGroup } from "./SettingsShell";
import { createMessageToast } from "../ink/messageToast";
import type { ConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";

/** XM1: every bundled and installed Extension folder, with Add (XM5), Update (XM8) and Remove or Reset (XM10). Each change is one native alert, then one call. */
export const AllExtensions = (props: { connection: ConnectedProject }) => {
  const { app } = untrack(() => props.connection);
  const [rows, setRows] = createSignal<ExtensionRow[]>([]);
  const [available, setAvailable] = createSignal<AvailableExtension[]>([]);
  const [source, setSource] = createSignal("");
  const [refused, setRefused] = createSignal<string | null>(null);
  const [dismissed, setDismissed] = createSignal<string | null>(null);

  createMessageToast({ started: true, notice: true, get message() { return refused() && refused() !== dismissed() ? refused() : null; }, dismiss: () => setDismissed(refused()) });

  const read = async () => {
    setRows(await app.rpc("extension.list", null));
    setAvailable(await app.rpc("extension.available", null));
  };

  onSettled(() => void failureOf(read));

  const run = async (change: () => Promise<void>) => {
    setRefused(await failureOf(change));
    await failureOf(read);
  };

  const accepted = async (title: string, message: string, okLabel: string) => answerOf(await app.ask({ title, message, okLabel, cancelLabel: copy.cancelAdd })).accepted;

  const add = (from: string) => run(async () => {
    const staged = await app.rpc("extension.stage", { source: from });

    if (!await accepted(copy.addTitle(staged.name), copy.addMessage(staged.source, staged.version, copy.addedList(staged.uses)), copy.addExtension)) return;

    await app.rpc("extension.install", { id: staged.id });
    setSource("");
  });

  const update = (row: ExtensionRow) => run(async () => {
    const staged = await app.rpc("extension.stage", { dir: row.dir });

    if (!await accepted(copy.updateTitle(row.name), copy.updateMessage(staged.version, copy.addedList(staged.added)), copy.updateExtension)) return;

    await app.rpc("extension.update", { id: staged.id });
  });

  const clear = (row: ExtensionRow) => run(async () => {
    const bundled = row.source === "bundled";

    if (!await accepted(bundled ? copy.resetTitle(row.name) : copy.removeTitle(row.name), bundled ? copy.resetMessage : copy.removeMessage, bundled ? copy.resetExtension : copy.removeExtension)) return;

    await app.rpc("extension.remove", { dir: row.dir });
  });

  return <>
    <SettingsGroup name={copy.allExtensions}>
      <For each={rows()} keyed={false}>{row => <div class="extension-row">
        <div class="extension-head">
          <span>{row().name}</span>
          <span>
            <Show when={row().source === "installed" && row().chosen}><BusyButton kind="quiet" busyLabel={copy.updatingExtension} onClick={() => update(row())}>{copy.updateExtension}</BusyButton></Show>
            <BusyButton kind="quiet" busyLabel={copy.removing} onClick={() => clear(row())}>{row().source === "bundled" ? copy.resetExtension : copy.removeExtension}</BusyButton>
          </span>
        </div>
        <p class="extension-description">{[copy.extensionSource[row().source], row().version, row().on ? copy.extensionOn : copy.extensionOff, row().chosen ? null : copy.extensionShadowed].filter(Boolean).join(" · ")}</p>
        <Show when={row().value}>{line => <p class="extension-description">{line()}</p>}</Show>
      </div>}</For>
      <div class="extension-row">
        <label class="extension-text"><span>{copy.addSource}</span>
          <input class="field-frame" type="text" aria-label={copy.addSource} value={source()} onInput={event => setSource(event.currentTarget.value)} />
        </label>
        <BusyButton kind="quiet" busyLabel={copy.addingExtension} onClick={() => add(source().trim())}>{copy.addExtension}</BusyButton>
      </div>
    </SettingsGroup>
    <Show when={available().length > 0}>
      <SettingsGroup name={copy.availableExtensions}>
        <For each={available()} keyed={false}>{each => <div class="extension-row">
          <div class="extension-head">
            <span>{each().name}</span>
            <BusyButton kind="quiet" busyLabel={copy.addingExtension} onClick={() => add(each().source)}>{copy.addExtension}</BusyButton>
          </div>
          <p class="extension-description">{[each().source, each().version].filter(Boolean).join(" · ")}</p>
        </div>}</For>
      </SettingsGroup>
    </Show>
  </>;
};
