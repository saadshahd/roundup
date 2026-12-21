import { plainFailure } from "../app/refusalCopy";
import type { App, CapturePort } from "../app/seam";
import { createSignal, createUniqueId, For, Show } from "solid-js";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";
import { KeyChip } from "../keys/KeyChip";
import { StatusNote } from "../ink/MountedLine";
import { createMessageToast } from "../ink/messageToast";
import { type KeyText, leaderKeys, ACTION_ROWS, CHORDS, LEADER, defaultPress, pressOf, recordable, shortcutLabel, CHORD_ROWS, LEADER_ROWS } from "../keys/chords";
import { checkRecorded, holderOf, isModifier, ownerOf, shortcutsWith } from "./shortcutRules";
import { registerKeys } from "../keys/registry";
import { appSettings, saveAppSettings } from "./preferences";

/** Ark's existing key registry owns recording as a modal layer, ahead of App shortcuts. */
const ROWS = {
  quickAdd: { label: copy.quickAddTodo, hint: copy.quickAddHint },
  quickAddAnywhere: { label: copy.quickAddAnywhere, hint: copy.quickAddAnywhereHint },
} as const;

const fallbackOf = (field: keyof typeof ROWS) => field === "quickAdd" ? "alt+meta+KeyT" : "";

type Mode = { kind: "record"; name: string } | { kind: "find" };

/** U5239a to U5239e: one row per named action with its keys, a key to record for each, a lookup by key and the overrides saved to a file. */
export const ShortcutSettings = (props: { capture?: CapturePort | undefined; app?: App | undefined; project: () => string | null; onFailure: (message: string | null) => void }) => {
  const [mode, setMode] = createSignal<Mode | null>(null);
  const [failed, setFailed] = createSignal<{ at: string; message: string } | null>(null);
  const [found, setFound] = createSignal<string | null>(null);

  // Read from the table, not `listActions`: its availability reads the key registry's layers, and registering a row's layer would rerun the list for ever.
  const keysOf = (row: (typeof ACTION_ROWS)[number]) => "press" in row ? leaderKeys(row) : row.keys;

  const overrides = () => appSettings().shortcuts;
  let active: HTMLElement | undefined;

  const stop = () => { setMode(null); setFailed(null); };

  const failure = (at: string) => (message: string | null) => setFailed(message === null ? null : { at, message });

  createMessageToast({
    started: true,
    get message() { return failed()?.message; },
    dismiss: () => setFailed(null),
  });

  const record = async (name: string, event: KeyboardEvent) => {
    const checked = checkRecorded(name, event);

    if ("refusal" in checked) return failure(name)(checked.refusal);

    await change(name, checked.press);
  };

  const change = async (name: string, press: string | null) => {
    const restored = press === null ? defaultPress(name) : undefined;
    const taken = restored ? holderOf(restored, name) : undefined;

    if (taken) return failure(name)(copy.shortcutRefusal(shortcutLabel(restored!), taken));

    setFailed(null);
    props.onFailure(await saveAppSettings({ shortcuts: shortcutsWith(name, press) }, props.capture));
    setMode(null);
  };

  const look = (event: KeyboardEvent) => {
    const press = pressOf(event);
    const owner = ownerOf(press);
    const label = shortcutLabel(press, event.key);

    setFound(owner ? copy.chordIs(label, owner) : copy.chordFree(label));
    setMode(null);
  };

  registerKeys({ kind: "layer", element: () => active, active: () => mode() !== null, modal: true }, [
    { chords: ["Escape"], run: stop },
    { chords: ["[Control]+[Alt]+[Meta]+[Shift]+(.+)"], when: event => !isModifier(event), run: event => {
      const current = mode();

      if (current?.kind === "record") void record(current.name, event);
      else if (current) look(event);
    } },
  ]);

  const recording = (name: string) => {
    const current = mode();

    return current?.kind === "record" && current.name === name;
  };

  const begin = (next: Mode) => (event: MouseEvent & { currentTarget: HTMLElement }) => { active = event.currentTarget; setFound(null); setFailed(null); setMode(next); };

  const beginRecord = (name: string) => begin({ kind: "record", name });

  const save = async () => {
    const project = props.project();

    if (!props.app || project === null) return;

    props.onFailure(null);

    try {
      const path = await props.app.chooseSavePath("shortcuts.json");

      if (path !== null) await props.app.forProject(project).rpc("shortcuts.export", { path, keys: overrides() });
    } catch (error) {
      props.onFailure(error instanceof Error ? plainFailure(error) : String(error));
    }
  };

  return <>
    <div class="settings-field">
      <div class="settings-shortcut">
        <button data-button="quiet" type="button" aria-pressed={mode()?.kind === "find" ? "true" : "false"} onClick={begin({ kind: "find" })}>{mode()?.kind === "find" ? copy.recordShortcut : copy.findKey}</button>
        <BusyButton kind="quiet" disabled={Object.keys(overrides()).length === 0 || props.project() === null} busyLabel={copy.saving} onClick={() => save()}>{copy.saveToFile}</BusyButton>
      </div>
    </div>
    <StatusNote text={found() ?? (props.project() === null ? copy.openProjectFirst : null)} />
    <For each={ACTION_ROWS}>{row => row.name === "todo.capture"
      ? <><ShortcutSetting field="quickAdd" {...props} /><ShortcutSetting field="quickAddAnywhere" {...props} /></>
      : <ActionShortcut label={row.what} keys={keysOf(row)} recording={recording(row.name)}
          {...(CHORD_ROWS.some(chord => chord.name === row.name && recordable(chord)) ? { onRecord: beginRecord(row.name) } : {})}
          overridden={row.name in overrides()} onReset={() => change(row.name, null)} />}</For>
  </>;
};

/** One action's row: its label and keys, and where recordable the button to press a new key and the Reset. */
const ActionShortcut = (props: { label: string; keys: KeyText; recording: boolean; overridden: boolean; onRecord?: ((event: MouseEvent & { currentTarget: HTMLElement }) => void) | undefined; onReset: () => void }) => {
  const caption = createUniqueId();
  const value = createUniqueId();

  return <div class="settings-field">
    <div class="settings-caption"><span id={caption} class="settings-field-caption">{props.label}</span></div>
    <div class="settings-shortcut">
      <Show when={props.onRecord} fallback={<span id={value}>{props.keys ? <KeyChip keys={props.keys} /> : <span>{copy.none}</span>}</span>}>
        <button data-button="quiet" type="button" aria-pressed={props.recording ? "true" : "false"} aria-labelledby={`${caption} ${value}`} onClick={event => props.onRecord?.(event)}>
          <span id={value}><Show when={props.recording} fallback={<KeyChip keys={props.keys} />}><span class="settings-recording-mark" aria-hidden="true">{copy.recordingMark}</span> {copy.recordShortcut}</Show></span>
        </button>
      </Show>
      <Show when={props.overridden}><IconButton aria-label={copy.reset} onClick={props.onReset}><Icon name="rotate-ccw" /></IconButton></Show>
    </div>
  </div>;
};

/** One recordable chord: the in-App quick add, or its opt-in Mac-wide twin. */
export const ShortcutSetting = (props: { field: keyof typeof ROWS; capture?: CapturePort | undefined; onFailure: (message: string | null) => void }) => {
  const row = ROWS[props.field];
  const key = () => props.field === "quickAdd" ? "quickAddKey" : "quickAddAnywhereKey";
  const press = () => appSettings()[props.field];
  const [recording, setRecording] = createSignal(false);
  const [failure, setFailure] = createSignal<string | null>(null);

  createMessageToast({
    started: true,
    get message() { return failure(); },
    dismiss: () => setFailure(null),
  });

  const caption = createUniqueId();
  const value = createUniqueId();
  const hint = createUniqueId();
  let button: HTMLButtonElement | undefined;
  const save = async (press: string, eventKey = "") => { setFailure(null); props.onFailure(await saveAppSettings({ [props.field]: press, [key()]: eventKey }, props.capture)); setRecording(false); };

  const take = (event: KeyboardEvent) => {
    if (!event.metaKey && !event.ctrlKey) return setFailure(copy.shortcutModifier);
    const press = pressOf(event);
    const reserved = new Map([["meta+KeyQ", copy.quitApp], ["meta+KeyH", copy.hideApp], ["meta+Space", copy.spotlight], ["meta+Tab", copy.switchApps]]);

    const holder = reserved.get(press)
      ?? CHORD_ROWS.find(row => row.what !== copy.captureATodo && row.presses.includes(press))?.what
      ?? LEADER_ROWS.find(row => row.press.toLowerCase() === press.toLowerCase())?.what;

    if (holder) return setFailure(copy.shortcutRefusal(shortcutLabel(press, event.key), holder));

    setFailure(null);
    save(press, event.key);
  };

  registerKeys({ kind: "layer", element: () => button, active: recording, modal: true }, [
    { chords: ["Escape"], run: () => { setRecording(false); setFailure(null); } },
    { chords: ["[Control]+[Alt]+[Meta]+[Shift]+(.+)"], when: event => !["Control", "Alt", "Meta", "Shift", "CapsLock"].includes(event.key) && !event.isComposing, run: take },
  ]);

  return <>
    <div class="settings-field">
      <div class="settings-caption"><span id={caption} class="settings-field-caption">{row.label}</span></div>
      <div class="settings-shortcut">
      <button ref={button} aria-describedby={hint} aria-pressed={recording() ? "true" : "false"} aria-invalid={failure() ? "true" : "false"} data-button="quiet" type="button" aria-labelledby={`${caption} ${value}`} onClick={() => { setRecording(true); setFailure(null); }}>
        <span id={value}><Show when={recording()} fallback={press() ? <KeyChip keys={shortcutLabel(press(), appSettings()[key()])} /> : <span>{copy.none}</span>}><span class="settings-recording-mark" aria-hidden="true">{copy.recordingMark}</span> {copy.recordShortcut}</Show></span>
      </button>
      <Show when={press() !== fallbackOf(props.field)}><IconButton aria-label={copy.reset} onClick={() => save(fallbackOf(props.field))}><Icon name="rotate-ccw" /></IconButton></Show>
      </div>
      <span id={hint} class="settings-hint">{row.hint}</span>
    </div>
  </>;
};
