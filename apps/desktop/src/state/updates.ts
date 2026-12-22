import { createContext, createEffect, createSignal, onCleanup, untrack, useContext } from "solid-js";
import type { Accessor } from "solid-js";
import { appSettings } from "../settings/preferences";
import type { App, AppSettingsPage, EarlierVersion, UpdateFacts, UpdateProgress } from "../app/seam";

export const PROGRAMS = ["roundup", "core"] as const;

export type Program = (typeof PROGRAMS)[number];

type ShownPage = NonNullable<AppSettingsPage>;

export type Updates = {
  facts: Accessor<UpdateFacts | null>;
  running(program: Program): boolean;
  progress: Accessor<UpdateProgress | null>;
  failure(program: Program): string | null;
  dismiss(program: Program): void;
  update(program: Program): Promise<void>;
  checking: Accessor<boolean>;
  checkFailed: Accessor<boolean>;
  dismissCheck(): void;
  check(): Promise<void>;
  earlier: Accessor<EarlierVersion[] | null>;
  reading: Accessor<boolean>;
  earlierFailed: Accessor<boolean>;
  dismissEarlier(): void;
  readEarlier(): Promise<void>;
  picked: Accessor<string | null>;
  pick(version: string): Promise<void>;
  looking: Accessor<boolean>;
  show(): void;
  onShow(listener: (page: ShownPage) => void): () => void;
};

export const createUpdates = (app: App, looking: Accessor<boolean> = () => appSettings().lookForUpdates): Updates => {
  const [facts, setFacts] = createSignal<UpdateFacts | null>(null);
  const [progress, setProgress] = createSignal<UpdateProgress | null>(null);
  const [running, setRunning] = createSignal<ReadonlySet<Program>>(new Set());

  const [failures, setFailures] = createSignal<
    Partial<Record<Program, string>>
  >({});

  const [earlier, setEarlier] = createSignal<EarlierVersion[] | null>(null);
  const [reading, setReading] = createSignal(false);
  const [earlierFailed, setEarlierFailed] = createSignal(false);
  const [picked, setPicked] = createSignal<string | null>(null);

  const [checking, setChecking] = createSignal(false);
  const [checkFailed, setCheckFailed] = createSignal(false);

  let heard = false;

  untrack(() => {
    onCleanup(app.onUpdateProgress(setProgress));
    onCleanup(app.onUpdatesChanged(next => { heard = true; setFacts(next); }));
    void app.updates().then(next => { if (!heard) setFacts(next); });
  });

  createEffect(looking, (on) => { void app.lookForUpdates(on); });

  const shows = new Set<(page: ShownPage) => void>();

  const clear = (program: Program) =>
    setFailures(({ [program]: _gone, ...rest }) => rest);

  return {
    facts,
    progress,
    running: (program) => running().has(program),
    failure: (program) => failures()[program] ?? null,
    dismiss: clear,
    checking,
    checkFailed,
    dismissCheck: () => setCheckFailed(false),
    check: async () => {
      if (checking()) return;

      setCheckFailed(false);
      setChecking(true);

      try {
        await app.checkUpdates();
      } catch (cause) {
        if (!(cause instanceof Error)) throw cause;

        setCheckFailed(true);
      } finally {
        setChecking(false);
      }
    },
    earlier,
    reading,
    earlierFailed,
    dismissEarlier: () => setEarlierFailed(false),
    readEarlier: async () => {
      if (untrack(reading)) return;

      setEarlierFailed(false);
      setReading(true);

      try {
        setEarlier(await app.earlierVersions());
      } catch (cause) {
        if (!(cause instanceof Error)) throw cause;

        setEarlierFailed(true);
      } finally {
        setReading(false);
      }
    },
    picked,
    pick: async (version) => {
      if (picked() !== null || running().has("roundup")) return;

      clear("roundup");
      setPicked(version);

      try {
        await app.installEarlierVersion(version);
      } catch (cause) {
        if (!(cause instanceof Error)) throw cause;

        setFailures((previous) => ({ ...previous, roundup: cause.message }));
      } finally {
        setProgress(null);
        setPicked(null);
      }
    },
    looking,
    show: () => shows.forEach((listener) => listener("updates")),
    onShow: (listener) => {
      shows.add(listener);

      return () => shows.delete(listener);
    },
    update: async (program) => {
      if (running().has(program) || picked() !== null) return;

      clear(program);
      setRunning((previous) => new Set(previous).add(program));

      try {
        if (program === "roundup") await app.installUpdate();
        else setFacts(await app.updateCore());
      } catch (cause) {
        if (!(cause instanceof Error)) throw cause;

        setFailures((previous) => ({ ...previous, [program]: cause.message }));
      } finally {
        setProgress(null);
        setRunning(
          (previous) => new Set([...previous].filter((item) => item !== program)),
        );
      }
    },
  };
};

const unknown: Updates = { facts: () => null, progress: () => null, running: () => false, failure: () => null, dismiss: () => {}, earlier: () => null, reading: () => false, earlierFailed: () => false, dismissEarlier: () => {}, readEarlier: async () => {}, picked: () => null, pick: async () => {}, checking: () => false, checkFailed: () => false, looking: () => true, dismissCheck: () => {}, check: async () => {}, update: async () => {}, show: () => {}, onShow: () => () => {} };

const UpdatesContext = createContext<Updates>(unknown);

export const UpdatesProvider = UpdatesContext;

export const useUpdates = (): Updates => useContext(UpdatesContext);
