import { createEffect, createMemo, createRoot, createSignal, onCleanup, untrack } from "solid-js";
import PQueue from "p-queue";
import { makeEventListener } from "@solid-primitives/event-listener";
import { dequal } from "dequal";
import * as v from "valibot";
import tokens from "../tokens.css?type&inline";
import { storageOpened, storageSchema, storedValue } from "../state/storage";
import { DEFAULT_FONT_SIZE, MIN_FONT_SIZE, MAX_FONT_SIZE } from "../terminal/fontSize";
import { fileKeys, lookColours, lookSettings } from "./configFile";
import type { CapturePort, AppSeam } from "../app/seam";
import { takeStartEngine } from "./startEngine";

const tokenNumber = (name: string) => Number.parseFloat(new RegExp(`--${name}:\\s*([^;]+);`).exec(tokens)![1]!);

export const terminalRanges = {
  fontSize: { min: MIN_FONT_SIZE, max: MAX_FONT_SIZE, step: 1 },
  lineHeight: { min: tokenNumber("line-terminal-min"), max: tokenNumber("line-terminal-max"), step: tokenNumber("terminal-type-step") },
  letterSpacing: { min: tokenNumber("letter-terminal-min"), max: tokenNumber("letter-terminal-max"), step: tokenNumber("terminal-type-step") },
} as const;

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
  lookForUpdates: v.fallback(v.boolean(), true),
  codeEditor: v.fallback(v.string(), ""),
  linksHeader: v.fallback(v.boolean(), true),
  gpuTerminal: v.fallback(v.boolean(), false),
  quickAdd: v.fallback(v.pipe(v.string(), v.regex(/^(?=.*(?:meta|ctrl)\+)(?:ctrl\+)?(?:alt\+)?(?:meta\+)?(?:shift\+)?[A-Za-z][A-Za-z0-9]*$/)), "alt+meta+KeyT"),
  quickAddKey: v.fallback(v.string(), ""),
  quickAddAnywhere: v.fallback(v.pipe(v.string(), v.regex(/^(?:(?=.*(?:meta|ctrl)\+)(?:ctrl\+)?(?:alt\+)?(?:meta\+)?(?:shift\+)?[A-Za-z][A-Za-z0-9]*)?$/)), ""),
  quickAddAnywhereKey: v.fallback(v.string(), ""),
  shortcuts: v.fallback(v.record(v.string(), v.pipe(v.string(), v.regex(/^(?=.*(?:meta|ctrl)\+)(?:ctrl\+)?(?:alt\+)?(?:meta\+)?(?:shift\+)?[A-Za-z][A-Za-z0-9]*$/))), {}),
  mode: v.fallback(v.picklist(["dark", "light", "system"]), "system"),
  suppressed: v.fallback(v.pipe(v.array(v.unknown()), v.transform(keys => questionKeys.filter(key => keys.includes(key)))), []),
  iconNames: v.fallback(v.picklist(["hide", "once", "always"]), "once"),
  overloadQuiet: v.fallback(v.nullable(v.variant("kind", [v.object({ kind: v.literal("clears") }), v.object({ kind: v.literal("until"), at: v.number() })])), null),
  tipShows: v.fallback(v.record(v.string(), v.pipe(v.number(), v.integer(), v.minValue(0))), {}),
  stateAlerts: v.fallback(
    v.object({ working: stateRow(none), blocked: stateRow(none), "needs-you": stateRow(needsYou), error: stateRow(error), done: stateRow(done) }),
    { working: none, blocked: none, "needs-you": needsYou, error, done },
  ),
}));

type Preferences = v.InferOutput<typeof schema>;

export const alertStates = ["working", "blocked", "needs-you", "error", "done"] as const;

export const alertChoices = ["alert", "sound", "badge"] as const;

const [written, setWritten] = createSignal<object>({});

const storage = storedValue("roundup:app-settings", schema, () => setWritten({}));

const stored = createRoot(() => createMemo((): Preferences => {
  storageOpened();
  written();

  return storage.read() ?? v.parse(schema, {});
}));

export const storedSettings = (): Preferences => stored();

const settings = createRoot(() => createMemo((): Preferences => {
  const chosen = stored();

  return { ...chosen, ...lookSettings(), shortcuts: { ...chosen.shortcuts, ...fileKeys() } };
}));

export const appSettings = (): Preferences => settings();

export const terminalType = (settings = appSettings()) => ({
  fontFamily: settings.fontFamily || /--font-terminal:\s*([^;]+);/.exec(tokens)![1]!.trim(),
  fontSize: settings.fontSize,
  fontWeight: settings.fontWeight,
  lineHeight: settings.lineHeight,
  letterSpacing: settings.letterSpacing,
});

const defaults = new Map(Object.entries(v.parse(schema, {})));

const changedFromDefaults = (settings: Preferences): Preferences => {
  const changed = Object.entries(v.parse(schema, settings)).filter(([key, value]) => !dequal(value, defaults.get(key)));

  // SAFETY: every field of the schema falls back on read, so the delta parses back to a full record.
  return Object.fromEntries(changed) as Preferences;
};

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

export const applyAppAppearance = () => {
  rootOwned = true;
  createEffect(appSettings, paintRoot);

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

const LAUNCHES: ReadonlySet<string> = new Set(["agent.spawn", "rail.startDoor", "agent.restartMode"]);

const launchDefaults = (method: string, params: Parameters<AppSeam["rpc"]>[1], settings: { engine: string; model: string }) => {
  const named = params && "engine" in params && params.engine ? params.engine : takeStartEngine(method);
  const own = named ?? settings.engine;
  const savedModel = named === undefined || named === settings.engine ? settings.model : "";
  const keepsModel = own && savedModel && !(params && "model" in params && params.model);

  return Object.assign({}, own ? { engine: own } : undefined, keepsModel ? { model: savedModel } : undefined);
};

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

  const editor = () => untrack(appSettings).codeEditor || undefined;

  return {
    ...app,
    rpc,
    openTarget: (target, chosen) => app.openTarget(target, chosen ?? editor()),
    openInEditor: (path, line, chosen) => app.openInEditor(path, line, chosen ?? editor()),
    get showContextMenu() { return app.showContextMenu; },
  };
};

const DARK_SCHEME = "(prefers-color-scheme: dark)";

export const appDark = (): boolean => {
  const mode = appSettings().mode;

  return mode === "system" ? (window.matchMedia?.(DARK_SCHEME).matches ?? false) : mode === "dark";
};

export const followAppAppearance = (changed: () => void): (() => void) => {
  const query = window.matchMedia?.(DARK_SCHEME);

  const dispose = createRoot(dispose => {
    const mode = createMemo(() => appSettings().mode);

    createEffect(mode, () => {
      if (rootOwned) paintRoot(untrack(appSettings));
      untrack(changed);
    }, { defer: true });

    return dispose;
  });

  const unfollow = query && makeEventListener(query, "change", () => { if (appSettings().mode === "system") changed(); });

  return () => { dispose(); unfollow?.(); };
};

export const appIsDark = () => {
  const [dark, setDark] = createSignal(untrack(appDark));

  onCleanup(followAppAppearance(() => setDark(appDark())));

  return dark;
};
