import { createEffect, createSignal, For, Show, untrack } from "solid-js";
import { Tabs, useTabsContext } from "../ui/Tabs";
import type { JSX } from "@solidjs/web";
import type { SettingValue } from "@contracts/extension_settings/SettingValue";
import type { Capability } from "@contracts/extension/Capability";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { SettingsGroup } from "./SettingsShell";
import { Switch } from "../ui/Switch";
import { Select } from "../ui/Select";
import { createMessageToast } from "../ink/messageToast";
import { failureOf } from "../app/failureOf";
import { CONFLICT_CODE, NOT_FOUND_CODE, RpcError } from "../app/seam";
import type { ConnectedProject } from "../state/connectedProject";
import { AllExtensions, type ExtensionRows } from "./AllExtensions";

type ExtensionEntry = { dir: string; name: string };

/** HU10, JR22: each Extension in this Project with a switch; `extension.settings` refuses the others. */
export const createExtensionEntries = (connection: () => ConnectedProject | undefined) => {
  const [entries, setEntries] = createSignal<ExtensionEntry[]>([]);

  createEffect(connection, open => {
    setEntries([]);

    if (!open) return;

    let stale = false;

    void (async () => {
      const found: ExtensionEntry[] = [];

      try {
        for (const { dir, name } of await open.app.rpc("extension.capabilities", null)) {
          const read = await open.app.rpc("extension.settings", { dir }).catch((error: Error) => {
            logFailure("extension.settings", error);

            return null;
          });

          if (read) found.push({ dir, name });
        }
      } catch (error) {
        logFailure("extension.capabilities", error);

        return;
      }

      if (!stale) setEntries(found);
    })();

    return () => { stale = true; };
  });

  return entries;
};

const wholeNumber = (text: string): number | null => /^\d+$/.test(text.trim()) && Number(text) >= 1 ? Number(text) : null;

const Row = (props: { refused?: string | null | undefined; children: JSX.Element }) => {
  const [dismissed, setDismissed] = createSignal<string | null>(null);

  createMessageToast({ started: true, notice: true, get message() { return props.refused && props.refused !== dismissed() ? props.refused : null; }, dismiss: () => setDismissed(props.refused ?? null) });

  return <div class="extension-row" data-invalid={props.refused ? "" : undefined}>{props.children}</div>;
};

const SecretRow = (props: { label: string; name: string; kept: boolean; save: (value: string) => Promise<void> }) => {
  const [typed, setTyped] = createSignal("");
  let field: HTMLInputElement | undefined;

  const press = async () => {
    if (!props.kept && typed() === "") return field?.focus();

    await props.save(typed());
    setTyped("");
  };

  return <div class="extension-text">
    <div class="extension-head"><span>{props.label}</span><span>{props.kept ? copy.secretSet : copy.secretNotSet}</span></div>
    <div class="extension-head">
      <input ref={field} class="field-frame" type="password" autocomplete="off" aria-label={props.label} value={typed()} onInput={event => setTyped(event.currentTarget.value)} />
      <BusyButton kind="quiet" busyLabel={copy.secretSaving} onClick={press}>{props.kept ? copy.secretSave : copy.secretAdd}</BusyButton>
    </div>
    <span class="settings-hint">{copy.secretHint(props.name)}</span>
  </div>;
};

const HeadersRow = (props: { label: string; names: string[]; save: (header: string, value: string) => Promise<void> }) => {
  const [name, setName] = createSignal("");
  const [typed, setTyped] = createSignal("");

  return <div class="extension-text" role="group" aria-label={props.label}><span>{props.label}</span>
    <For each={props.names}>{header => <span>{copy.extensionFacts(header, copy.secretSet)}
      <BusyButton kind="quiet" busyLabel={copy.secretSaving} aria-label={copy.removeNamed(header)} onClick={() => props.save(header, "")}>{copy.removeExtension}</BusyButton>
    </span>}</For>
    <input class="field-frame" type="text" autocomplete="off" aria-label={copy.headerName} placeholder={copy.headerName} value={name()} onInput={event => setName(event.currentTarget.value)} />
    <input class="field-frame" type="password" autocomplete="off" aria-label={copy.headerValue} placeholder={copy.headerValue} value={typed()} onInput={event => setTyped(event.currentTarget.value)} />
    <BusyButton kind="quiet" busyLabel={copy.secretSaving} onClick={() => props.save(name().trim(), typed()).then(() => { setName(""); setTyped(""); })}>{copy.secretSave}</BusyButton>
  </div>;
};

/** HU10: the page of one Extension, or why it has no settings to draw. It reads again each time it is `selected`. Drawn from what it declares, for the Project it is about. Each change is one `extension.setSetting`, and a refusal shows on its row with the Daemon's reason. */
export const ExtensionPage = (props: { connection: ConnectedProject; dir: string; name: string; selected?: boolean }) => {
  // One page per Extension and Project: the Show and For that mount it key on both.
  const { app } = untrack(() => props.connection);
  const dir = untrack(() => props.dir);
  const [absent, setAbsent] = createSignal<string | null>(copy.extensionLoading);
  const [on, setOn] = createSignal(false);
  const [settings, setSettings] = createSignal<SettingValue[]>([]);
  const [description, setDescription] = createSignal<string | null>(null);
  const [waiting, setWaiting] = createSignal<Capability[]>([]);
  const [refused, setRefused] = createSignal<Record<string, string | null>>({});
  const refuse = (key: string, reason: string | null) => setRefused(all => ({ ...all, [key]: reason }));

  const read = async () => {
    const found = await app.rpc("extension.settings", { dir }).catch((failure: Error) => {
      const code = failure instanceof RpcError ? failure.code : null;

      if (code === NOT_FOUND_CODE) return void setAbsent(copy.extensionNotLoaded);

      if (code === CONFLICT_CODE) return void setAbsent(copy.extensionNoSettings);

      setAbsent(copy.extensionUnread);

      throw failure;
    });

    if (!found) return;

    setAbsent(null);
    setOn(found.on);
    setSettings(found.settings);
    setDescription(found.description ?? null);
    setWaiting(found.waiting);
  };

  createEffect(() => props.selected !== false, selected => {
    if (selected) void failureOf(read).then(reason => refuse("", reason));
  });

  const turn = async (next: boolean) => {
    refuse("", await failureOf(async () => { await app.rpc("extension.setOn", { dir, on: next }); }));
    await failureOf(read);
  };

  // EP5: a later version's added capabilities are approved here, once per Mac.
  const allow = async () => {
    const uses = waiting();
    const name = untrack(() => props.name);

    refuse("approve", await failureOf(async () => { await app.rpc("extension.approve", { dir, name, uses }); }));
    await failureOf(read);
  };

  // HU9: a row that applies only while another setting has a value hides otherwise, its stored value kept.
  const applies = (setting: SettingValue) => {
    const { when } = setting;

    return !when || settings().find(other => other.name === when.setting)?.value === when.equals;
  };

  const write = async (name: string, value: string | number | boolean) => {
    refuse(name, await failureOf(async () => { await app.rpc("extension.setSetting", { dir, name, value }); }));
    await failureOf(read);
  };

  const saveSecret = async (name: string, value: string, header?: string) => {
    refuse(name, await failureOf(async () => { await app.rpc("extension.setSecret", header === undefined ? { dir, name, value } : { dir, name, value, header }); }));
    await failureOf(read);
  };

  const control = (setting: SettingValue) => {
    if (setting.type === "bool") return <Switch checked={setting.value === true} onCheckedChange={checked => void write(setting.name, checked)}>{setting.label}</Switch>;

    if (setting.type === "choice") return <Select label={setting.label} choices={(setting.choices ?? []).map(value => ({ value, label: value }))} value={String(setting.value)} onValueChange={value => void write(setting.name, value)} />;

    if (setting.type === "secret") return <SecretRow label={setting.label} name={props.name} kept={setting.value === "set"} save={value => saveSecret(setting.name, value)} />;

    if (setting.type === "headers") return <HeadersRow label={setting.label} names={Object.keys(setting.value ?? {})} save={(header, value) => saveSecret(setting.name, value, header)} />;

    if (setting.type === "text" || setting.type === "command") return <label class="extension-text"><span>{setting.label}</span>
      <input class="field-frame" type="text" aria-label={setting.label} value={String(setting.value)} onBlur={event => { if (event.currentTarget.value.trim() !== setting.value) void write(setting.name, event.currentTarget.value.trim()); }}
        onKeyDown={event => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); event.currentTarget.blur(); } }} />
      <span class="settings-hint">{copy.textHint}</span>
      <Show when={setting.type === "command" && waiting().includes("run")}><span class="settings-hint">{copy.commandWaits}</span></Show>
    </label>;

    const commit = (text: string) => {
      const count = wholeNumber(text);

      if (count === null) return refuse(setting.name, copy.capRefusal);

      if (count !== setting.value) void write(setting.name, count);
      else refuse(setting.name, null);
    };

    return <label class="extension-number"><span>{setting.label}</span>
      <input class="field-frame" type="text" inputmode="numeric" aria-label={setting.label} value={String(setting.value)} onBlur={event => commit(event.currentTarget.value)}
        onKeyDown={event => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); commit(event.currentTarget.value); } }} />
      <span class="settings-hint">{copy.numberHint}</span>
    </label>;
  };

  return <SettingsGroup name={props.name}>
    <Show when={absent() === null} fallback={<Row refused={refused()[""]}><p class="extension-description">{absent()}</p></Row>}>
    <Row refused={refused()[""] ?? refused()["approve"]}>
      <div class="extension-head">
        <Switch checked={on()} onCheckedChange={checked => void turn(checked)}>{props.name}</Switch>
        <Show when={on() && waiting().length > 0}>
          <BusyButton kind="quiet" busyLabel={copy.allowing} onClick={allow}>{copy.allow}</BusyButton>
        </Show>
      </div>
      <Show when={description()}>{line => <p class="extension-description">{line()}</p>}</Show>
      <Show when={on() && waiting().length > 0}>
        <p class="extension-added">{copy.added} {copy.addedList(waiting())}</p>
      </Show>
    </Row>
    <For each={settings()} keyed={false}>{setting => <Show when={applies(setting())}><Row refused={refused()[setting().name]}>{control(setting())}</Row></Show>}</For>
    </Show>
  </SettingsGroup>;
};

const ALL = "extensions:all";

const tabOf = (dir: string) => `extension:${dir}`;

/** HU10: the Extensions category of the Settings list, after General: one item per Extension with a switch. */
export const ExtensionTabs = (props: { entries: ExtensionEntry[] }) => (
  <>
    <div class="settings-category" aria-hidden="true">{copy.categoryExtensions(props.entries.length)}</div>
    <Tabs.Trigger value={ALL}>{copy.allExtensions}</Tabs.Trigger>
    <For each={props.entries} keyed={entry => entry.dir}>{entry => <Tabs.Trigger value={tabOf(entry().dir)}>{entry().name}</Tabs.Trigger>}</For>
  </>
);

export const ExtensionContents = (props: { extensions: ExtensionRows; connection: ConnectedProject | undefined }) => {
  const tabs = useTabsContext();

  return <>
    <Tabs.Content value={ALL}><Show when={props.connection} keyed>{open => <AllExtensions connection={open} extensions={props.extensions} />}</Show></Tabs.Content>
    <For each={props.extensions.entries()} keyed={entry => entry.dir}>{entry => <Tabs.Content value={tabOf(entry().dir)}>
      <Show when={props.connection} keyed>{open => <ExtensionPage connection={open} dir={entry().dir} name={entry().name} selected={tabs().value === tabOf(entry().dir)} />}</Show>
    </Tabs.Content>}</For>
  </>;
};
