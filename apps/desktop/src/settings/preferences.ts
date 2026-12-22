import { createEffect, createMemo, createRoot, createSignal, onCleanup, untrack } from "solid-js";
import PQueue from "p-queue";
import * as v from "valibot";
import tokens from "../tokens.css?type&inline";
import { storageOpened, storageSchema, storedValue } from "../state/storage";
import { DEFAULT_FONT_SIZE, MIN_FONT_SIZE, MAX_FONT_SIZE } from "../terminal/fontSize";
import { fileKeys, lookColours, lookSettings } from "./configFile";
import type { CapturePort, AppSeam } from "../app/seam";
import { takeStartEngine } from "./startEngine";

const tokenNumber = (name: string) => Number.parseFloat(new RegExp(`--${name}:\\s*([^;]+);`).exec(tokens)![1]!);

/** Inclusive xterm ranges shared by the stored parser and numeric editors. */
export const terminalRanges = {
  fontSize: { min: MIN_FONT_SIZE, max: MAX_FONT_SIZE, step: 1 },
  lineHeight: { min: tokenNumber("line-terminal-min"), max: tokenNumber("line-terminal-max"), step: tokenNumber("terminal-type-step") },
  letterSpacing: { min: tokenNumber("letter-terminal-min"), max: tokenNumber("letter-terminal-max"), step: tokenNumber("terminal-type-step") },
} as const;

// U5232a, U7259, U9216: needs-you has all three on; error has only its sound; done has only its alert; every other choice is off; each choice falls back alone.
type Row = { alert: boolean; sound: boolean; badge: boolean };

const rowDefault = (alert: boolean, sound: boolean, badge: boolean): Row => ({ alert, sound, badge });

const stateRow = (initial: Row) => v.fallback(
  v.object({ alert: v.fallback(v.boolean(), initial.alert), sound: v.fallback(v.boolean(), initial.sound), badge: v.fallback(v.boolean(), initial.badge) }),
  initial,
);

const none = rowDefault(false, false, false);

const needsYou = rowDefault(true, true, true);

const error = rowDefault(false, true, false);

const done = rowDefault(true, false, false);

/** U7157: every question that can stop being asked, each under its own stable key. */
export const questionKeys = ["close-terminal", "new-terminal-again", "new-workstream-again", "close-project", "rail-confirm"] as const;

export type QuestionKey = (typeof questionKeys)[number];

const schema = storageSchema("roundup:app-settings", v.object({
  permissionMode: v.fallback(v.picklist(["", "default", "acceptEdits", "plan", "auto"]), ""),
  engine: v.fallback(v.string(), ""),
  model: v.fallback(v.string(), ""),
  engineLabel: v.fallback(v.string(), ""),
  modelLabel: v.fallback(v.string(), ""),
  fontFamily: v.fallback(v.string(), ""),
  fontSize: v.fallback(v.pipe(v.number(), v.minValue(MIN_FONT_SIZE), v.maxValue(MAX_FONT_SIZE)), DEFAULT_FONT_SIZE),
  lineHeight: v.fallback(v.pipe(v.number(), v.minValue(terminalRanges.lineHeight.min), v.maxValue(terminalRanges.lineHeight.max)), tokenNumber("line-terminal")),
  letterSpacing: v.fallback(v.pipe(v.number(), v.minValue(terminalRanges.letterSpacing.min), v.maxValue(terminalRanges.letterSpacing.max)), tokenNumber("letter-terminal")),
  fontWeight: v.fallback(v.pipe(v.number(), v.check(value => [300, 400, 500, 600].includes(value))), tokenNumber("weight-terminal")),
  interfaceScale: v.fallback(v.picklist(["small", "default", "large"]), "default"),
  padWidth: v.fallback(v.picklist(["narrow", "wide", "full"]), "wide"),
  focusMarkers: v.fallback(v.boolean(), false),
  // U7208h: whether the App looks for roundup and herdr-core versions by itself.
  lookForUpdates: v.fallback(v.boolean(), true),
  // U6372a: the bundle id of the code editor; "" is Automatic.
  codeEditor: v.fallback(v.string(), ""),
  // U6372f: whether each Agent shows its links header and the Daemon reads links after a turn.
  linksHeader: v.fallback(v.boolean(), true),
  gpuTerminal: v.fallback(v.boolean(), false),
  quickAdd: v.fallback(v.pipe(v.string(), v.regex(/^(?=.*(?:meta|ctrl)\+)(?:ctrl\+)?(?:alt\+)?(?:meta\+)?(?:shift\+)?[A-Za-z][A-Za-z0-9]*$/)), "alt+meta+KeyT"),
  quickAddKey: v.fallback(v.string(), ""),
  // Mac-wide quick add: "" is none, and none registers no global shortcut.
  quickAddAnywhere: v.fallback(v.pipe(v.string(), v.regex(/^(?:(?=.*(?:meta|ctrl)\+)(?:ctrl\+)?(?:alt\+)?(?:meta\+)?(?:shift\+)?[A-Za-z][A-Za-z0-9]*)?$/)), ""),
  quickAddAnywhereKey: v.fallback(v.string(), ""),
  // U5239b: a saved press per action `name`; an entry that is not a press is dropped.
  shortcuts: v.fallback(v.record(v.string(), v.pipe(v.string(), v.regex(/^(?=.*(?:meta|ctrl)\+)(?:ctrl\+)?(?:alt\+)?(?:meta\+)?(?:shift\+)?[A-Za-z][A-Za-z0-9]*$/))), {}),
  mode: v.fallback(v.picklist(["dark", "light", "system"]), "system"),
  // U7157c: the questions the user chose not to be asked again; an entry that is not a known key is dropped.
  suppressed: v.fallback(v.pipe(v.array(v.unknown()), v.transform(keys => questionKeys.filter(key => keys.includes(key)))), []),
  // U7650a: whether a fixed tooltip never opens, opens once per icon, or opens every time.
  iconNames: v.fallback(v.picklist(["hide", "once", "always"]), "once"),
  // U7489a: how many times each icon's fixed tooltip has opened, by icon name.
  tipShows: v.fallback(v.record(v.string(), v.pipe(v.number(), v.integer(), v.minValue(0))), {}),
  stateAlerts: v.fallback(
    v.object({ working: stateRow(none), blocked: stateRow(none), "needs-you": stateRow(needsYou), error: stateRow(error), done: stateRow(done) }),
    { working: none, blocked: none, "needs-you": needsYou, error, done },
  ),
}));

type Preferences = v.InferOutput<typeof schema>;

/** The Kinds with choices (U5232), in Settings order, and the three choices each holds. */
export const alertStates = ["working", "blocked", "needs-you", "error", "done"] as const;

export const alertChoices = ["alert", "sound", "badge"] as const;

const [written, setWritten] = createSignal<object>({});

const storage = storedValue("roundup:app-settings", schema, () => setWritten({}));

const stored = createRoot(() => createMemo((): Preferences => {
  storageOpened();
  written();

  return storage.read() ?? v.parse(schema, {});
}));

/** What the user chose in App Settings, without the Config files' values: the record a save writes back. */
export const storedSettings = (): Preferences => stored();

const settings = createRoot(() => createMemo((): Preferences => {
  const chosen = stored();

  // MC40, MC41: a value in the Config files shows over the chosen one.
  return { ...chosen, ...lookSettings(), shortcuts: { ...chosen.shortcuts, ...fileKeys() } };
}));

/** One app-wide record, parsed once per change; each untrusted field defaults independently. The memo notifies all open Project tabs. */
export const appSettings = (): Preferences => settings();

/** Preview and real emulators resolve the same saved typography; Project zoom overrides size separately. */
export const terminalType = (settings = appSettings()) => ({
  fontFamily: settings.fontFamily || /--font-terminal:\s*([^;]+);/.exec(tokens)![1]!.trim(),
  fontSize: settings.fontSize,
  fontWeight: settings.fontWeight,
  lineHeight: settings.lineHeight,
  letterSpacing: settings.letterSpacing,
});

const defaults = new Map(Object.entries(v.parse(schema, {})));

/** U6276a: a value equal to its default is not stored, so a later default reaches the user. Reads fill the gaps. */
const changedFromDefaults = (settings: Preferences): Preferences => {
  const changed = Object.entries(v.parse(schema, settings)).filter(([key, value]) => JSON.stringify(value) !== JSON.stringify(defaults.get(key)));

  // SAFETY: every field of the schema falls back on read, so the delta parses back to a full record.
  return Object.fromEntries(changed) as Preferences;
};

/** A failed durable write changes nothing; the settings view shows the returned cause. */
const saving = new PQueue({ concurrency: 1 });

export const saveAppSettings = (patch: Partial<Preferences>, capture?: CapturePort): Promise<string | null> => {
  const captured = structuredClone(patch);

  return saving.add(async () => {
    const before = untrack(storedSettings);
    const replacement = captured.quickAddAnywhere !== undefined && captured.quickAddAnywhere !== before.quickAddAnywhere;

    try {
      if (replacement && capture) await capture.configure(captured.quickAddAnywhere! || null);
      const failure = await storage.write(changedFromDefaults({ ...before, ...captured }));

      if (failure && replacement && capture) await capture.configure(before.quickAddAnywhere || null);

      return failure;
    } catch (error) {
      return String(error);
    }
  });
};

let rootOwned = false;

const paintRoot = ({ mode, interfaceScale, focusMarkers }: Preferences) => {
  document.documentElement.dataset.interfaceScale = interfaceScale;
  document.documentElement.dataset.focusMarkers = String(focusMarkers);
  document.documentElement.dataset.mode = mode;

  if (mode === "system") document.documentElement.style.removeProperty("color-scheme");
  else document.documentElement.style.colorScheme = mode;
};

/** Own the root's explicit scheme for this App lifetime. System continues using the native media query. */
export const applyAppAppearance = () => {
  rootOwned = true;
  createEffect(appSettings, paintRoot);

  // MC40: the Tokens `look.json` colours; one dropped from the file returns to its stylesheet value.
  let coloured: string[] = [];

  createEffect(lookColours, colours => {
    const style = document.documentElement.style;

    for (const token of coloured) if (!(token in colours)) style.removeProperty(token);

    for (const [token, value] of Object.entries(colours)) style.setProperty(token, value);
    coloured = Object.keys(colours);
  });

  onCleanup(() => {
    rootOwned = false;
    delete document.documentElement.dataset.mode;
    delete document.documentElement.dataset.interfaceScale;
    delete document.documentElement.dataset.focusMarkers;
    document.documentElement.style.removeProperty("color-scheme");

    for (const token of Object.keys(lookColours())) document.documentElement.style.removeProperty(token);
  });
};

/** The user launch calls that receive the App's engine, Model and permission defaults. */
const LAUNCHES: ReadonlySet<string> = new Set(["agent.spawn", "rail.startDoor", "agent.restartMode"]);

const launchDefaults = (method: string, params: Parameters<AppSeam["rpc"]>[1], settings: { engine: string; model: string }) => {
  const named = params && "engine" in params && params.engine ? params.engine : takeStartEngine(method);
  const own = named ?? settings.engine;
  // The saved Model is its saved Engine's; another Engine's start does not carry it.
  const savedModel = named === undefined || named === settings.engine ? settings.model : "";
  const keepsModel = own && savedModel && !(params && "model" in params && params.model);

  return Object.assign({}, own ? { engine: own } : undefined, keepsModel ? { model: savedModel } : undefined);
};

/** Only user launch calls receive App defaults. A saved Door resumes its own engine/model; only its permission default changes. */
export const withAppSettings = (app: AppSeam, resumesDoor: (id: string | number | null) => boolean): AppSeam => {
  const rpc: AppSeam["rpc"] = (method, params) => {
    const settings = untrack(appSettings);

    const normal = !(params && "mode" in params && params.mode === "yolo");
    const permission = normal && settings.permissionMode ? { permissionMode: settings.permissionMode } : {};

    if (method === "rail.startDoor" && params && "id" in params && resumesDoor(params.id)) {
      return app.rpc(method, Object.assign({}, params, permission));
    }

    if (LAUNCHES.has(method)) {
      return app.rpc(method, Object.assign({}, params, launchDefaults(method, params, settings), permission));
    }

    if (method === "agent.resume") {
      return app.rpc(method, Object.assign({}, params, permission));
    }

    return app.rpc(method, params);
  };

  // U6372b: every open call carries the chosen code editor.
  const editor = () => untrack(appSettings).codeEditor || undefined;

  return {
    ...app,
    rpc,
    openTarget: (target, chosen) => app.openTarget(target, chosen ?? editor()),
    openInEditor: (path, line, chosen) => app.openInEditor(path, line, chosen ?? editor()),
    // The native menu responder can change after connecting a Project; read it when invoked.
    get showContextMenu() { return app.showContextMenu; },
  };
};

const DARK_SCHEME = "(prefers-color-scheme: dark)";

/** An explicit App choice overrides macOS; System reads the native media query each time. */
export const appDark = (): boolean => {
  const mode = appSettings().mode;

  return mode === "system" ? (window.matchMedia?.(DARK_SCHEME).matches ?? false) : mode === "dark";
};

/** Follow App and macOS choices; consumers apply their initial theme and release this watch when unmounted. */
export const followAppAppearance = (changed: () => void): (() => void) => {
  const query = window.matchMedia?.(DARK_SCHEME);

  const dispose = createRoot(dispose => {
    // A memo: another setting changing must not repaint the theme.
    const mode = createMemo(() => appSettings().mode);

    createEffect(mode, () => {
      if (rootOwned) paintRoot(untrack(appSettings));
      untrack(changed);
    }, { defer: true });

    return dispose;
  });

  const follow = () => { if (appSettings().mode === "system") changed(); };

  query?.addEventListener("change", follow);

  return () => { dispose(); query?.removeEventListener("change", follow); };
};

/** The App's dark theme as a signal, following its choice and macOS's until the owner is disposed. */
export const appIsDark = () => {
  const [dark, setDark] = createSignal(untrack(appDark));

  onCleanup(followAppAppearance(() => setDark(appDark())));

  return dark;
};
