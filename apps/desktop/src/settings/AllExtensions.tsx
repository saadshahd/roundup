import { createEffect, createSignal, For, onSettled, Show, untrack } from "solid-js";
import { logFailure } from "../app/log";
import type { AvailableExtension } from "@contracts/extension_install/AvailableExtension";
import type { ExtensionRow } from "@contracts/extension_install/ExtensionRow";
import { answerOf } from "../app/seam";
import { failureOf } from "../app/failureOf";
import { BusyButton } from "../ui/BusyButton";
import { Icon } from "../ink/Icon";
import { Switch } from "../ui/Switch";
import { SettingsGroup } from "./SettingsShell";
import { createMessageToast } from "../ink/messageToast";
import type { ConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";

export const createExtensionRows = (connection: () => ConnectedProject | undefined) => {
  const [rows, setRows] = createSignal<ExtensionRow[]>([]);
  const [loaded, setLoaded] = createSignal(false);

  const read = async () => {
    const open = untrack(connection);

    if (!open) return;

    const found = await open.app.rpc("extension.list", null);

    if (untrack(connection) === open) { setRows(found); setLoaded(true); }
  };

  createEffect(connection, () => {
    setRows([]);
    setLoaded(false);
    void read().catch((error: Error) => logFailure("extension.list", error));
  });

  return { rows, entries: () => loaded() ? rows().filter(row => row.chosen) : undefined, read };
};

export type ExtensionRows = ReturnType<typeof createExtensionRows>;

export const AllExtensions = (props: { connection: ConnectedProject; extensions: ExtensionRows }) => {
  const { app } = untrack(() => props.connection);
  const { rows, read: readRows } = untrack(() => props.extensions);
  const [available, setAvailable] = createSignal<AvailableExtension[]>([]);
  const [source, setSource] = createSignal("");
  const [sourceOpen, setSourceOpen] = createSignal(false);
  const [refused, setRefused] = createSignal<string | null>(null);
  const [dismissed, setDismissed] = createSignal<string | null>(null);

  createMessageToast({ started: true, notice: true, get message() { return refused() && refused() !== dismissed() ? refused() : null; }, dismiss: () => setDismissed(refused()) });

  const read = async () => {
    await readRows();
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
    setSourceOpen(false);
  });

  const addOrOpen = () => {
    if (sourceOpen() && source().trim() !== "") return add(source().trim());

    setSourceOpen(open => !open);

    return undefined;
  };

  const update = (row: ExtensionRow) => run(async () => {
    const staged = await app.rpc("extension.stage", { dir: row.dir });

    if (!await accepted(copy.updateTitle(row.name), copy.updateMessage(staged.version, copy.addedList(staged.added)), copy.updateExtension)) return;

    await app.rpc("extension.update", { id: staged.id });
  });

  const turn = (row: ExtensionRow, on: boolean) => run(async () => {
    await app.rpc("extension.setOn", { dir: row.dir, on });
  });

  const clear = (row: ExtensionRow) => run(async () => {
    const bundled = row.source === "bundled";

    if (!await accepted(bundled ? copy.resetTitle(row.name) : copy.removeTitle(row.name), bundled ? copy.resetMessage : copy.removeMessage, bundled ? copy.resetExtension : copy.removeExtension)) return;

    await app.rpc("extension.remove", { dir: row.dir });
  });

  return <>
    <SettingsGroup name={copy.allExtensions} action={<BusyButton kind="icon" class="word" aria-label={copy.addExtension} aria-expanded={sourceOpen() ? "true" : "false"} busyLabel={copy.addingExtension} onClick={addOrOpen}><Icon name="plus" /></BusyButton>}>
      <For each={rows()} keyed={false}>{row => <div class="extension-row">
        <div class="extension-head">
          <Switch checked={row().on} onCheckedChange={on => void turn(row(), on)}>{row().name}</Switch>
          <span>
            <Show when={row().source === "installed" && row().chosen}><BusyButton kind="icon" class="word" aria-label={copy.updateExtension} busyLabel={copy.updatingExtension} onClick={() => update(row())}><Icon name="download" /></BusyButton></Show>
            <BusyButton kind="icon" class="word" aria-label={row().source === "bundled" ? copy.resetExtension : copy.removeExtension} busyLabel={copy.removing} onClick={() => clear(row())}><Icon name={row().source === "bundled" ? "rotate-ccw" : "trash"} /></BusyButton>
          </span>
        </div>
        <p class="extension-description">{copy.extensionFacts(copy.extensionSource[row().source], row().version, row().chosen ? null : copy.extensionShadowed)}</p>
        <Show when={row().value}>{line => <p class="extension-description">{line()}</p>}</Show>
      </div>}</For>
      <Show when={sourceOpen()}><div class="extension-row">
        <label class="extension-text"><span>{copy.addSource}</span>
          <input class="field-frame" type="text" aria-label={copy.addSource} value={source()} onInput={event => setSource(event.currentTarget.value)} onKeyDown={event => { if (event.key === "Enter" && source().trim() !== "") void add(source().trim()); }} />
        </label>
      </div></Show>
    </SettingsGroup>
    <Show when={available().length > 0}>
      <SettingsGroup name={copy.availableExtensions}>
        <For each={available()} keyed={false}>{each => <div class="extension-row">
          <div class="extension-head">
            <span>{each().name}</span>
            <BusyButton kind="icon" class="word" aria-label={copy.addExtension} busyLabel={copy.addingExtension} onClick={() => add(each().source)}><Icon name="plus" /></BusyButton>
          </div>
          <p class="extension-description">{copy.extensionFacts(each().source, each().version)}</p>
        </div>}</For>
      </SettingsGroup>
    </Show>
  </>;
};
