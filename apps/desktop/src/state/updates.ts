import { createContext, createEffect, createSignal, onCleanup, untrack, useContext } from "solid-js";
import type { Accessor } from "solid-js";
import { appSettings } from "../settings/preferences";
import type { App, AppSettingsPage, EarlierVersion, UpdateFacts, UpdateProgress } from "../app/seam";

/** U7208: the two programs an update row names. */
export const PROGRAMS = ["roundup", "core"] as const;

export type Program = (typeof PROGRAMS)[number];

/** The page `show` asks for. */
type ShownPage = NonNullable<AppSettingsPage>;

export type Updates = {
  /** What the App last said, `null` until it first answers. */
  facts: Accessor<UpdateFacts | null>;
  /** U7208b, U7208c: the program's update is running; its button is busy (U170). */
  running(program: Program): boolean;
  /** U7208b: how far roundup's install has come, `null` until the updater reports and once the install ends. */
  progress: Accessor<UpdateProgress | null>;
  /** The one-line cause of the program's last failed update, until the next attempt or Dismiss. */
  failure(program: Program): string | null;
  dismiss(program: Program): void;
  /** Runs the program's update: roundup installs and relaunches, herdr-core runs `herdr-core update` and shows the version it left. */
  update(program: Program): Promise<void>;
  /** U7208g: a check for updates is running; its button is busy (U170). */
  checking: Accessor<boolean>;
  /** Whether the last check failed, until the next check or Dismiss. */
  checkFailed: Accessor<boolean>;
  dismissCheck(): void;
  /** Reads both feeds now; the facts arrive as `updates-changed`. A second call while one runs does nothing. */
  check(): Promise<void>;
  /** U10408a: the earlier Stable versions the App last listed, `null` until the first read ends. */
  earlier: Accessor<EarlierVersion[] | null>;
  /** U10408b: a list read is running. */
  reading: Accessor<boolean>;
  /** U10408b: whether the last list read failed, until the next read or Dismiss. */
  earlierFailed: Accessor<boolean>;
  dismissEarlier(): void;
  /** U10408a: reads the list; a second call while one runs does nothing. A failure keeps the last list. */
  readEarlier(): Promise<void>;
  /** U10408e: the version being installed from the list, `null` when none is. */
  picked: Accessor<string | null>;
  /** U10408d: installs exactly `version`, as `update("roundup")` installs the ready one; a second call while any install runs does nothing. */
  pick(version: string): Promise<void>;
  /** U7208h: whether `Look for updates` is On. */
  looking: Accessor<boolean>;
  /** U7208e: asks Settings to show its Updates page. */
  show(): void;
  /** What shows the page: Settings listens, and is told which page. */
  onShow(listener: (page: ShownPage) => void): () => void;
};

/** U7208d: the facts the App holds, at launch and after each hourly look. */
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

  // An hourly look that lands first outranks the answer to the launch read.
  let heard = false;

  untrack(() => {
    onCleanup(app.onUpdateProgress(setProgress));
    onCleanup(app.onUpdatesChanged(next => { heard = true; setFacts(next); }));
    void app.updates().then(next => { if (!heard) setFacts(next); });
  });

  // U7208h: the App hears the saved value at start and each change.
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

/** What Settings shows when nothing provides the facts: no rows. */
const unknown: Updates = { facts: () => null, progress: () => null, running: () => false, failure: () => null, dismiss: () => {}, earlier: () => null, reading: () => false, earlierFailed: () => false, dismissEarlier: () => {}, readEarlier: async () => {}, picked: () => null, pick: async () => {}, checking: () => false, checkFailed: () => false, looking: () => true, dismissCheck: () => {}, check: async () => {}, update: async () => {}, show: () => {}, onShow: () => () => {} };

const UpdatesContext = createContext<Updates>(unknown);

export const UpdatesProvider = UpdatesContext;

export const useUpdates = (): Updates => useContext(UpdatesContext);
