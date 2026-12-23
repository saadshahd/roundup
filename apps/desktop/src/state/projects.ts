import { plainFailure } from "../app/refusalCopy";
import { createSignal, onCleanup, untrack, type Accessor } from "solid-js";
import * as v from "valibot";
import { command } from "../app/command";
import type { App, DaemonExit, Project } from "../app/seam";
import { DAEMON_STUCK, retryRead, RpcError } from "../app/seam";
import { captureFocus } from "../keys/focus";
import { modalOpen, questionPending } from "../keys/registry";
import { createClosedTabs } from "./closedTabs";
import { copy } from "./copy";
import { storageSchema, storedValue } from "./storage";

export type OpenTab = {
  project: Project;
  exit: DaemonExit | null;
  notRunning?: boolean;
  reopenFailure: string | null;
  generation: number;
};

export type ProjectsState = {
  loaded: Accessor<boolean>;
  tabs: Accessor<OpenTab[]>;
  active: Accessor<string | null>;
  failure: Accessor<string | null>;
  readFailure: Accessor<string | null>;
  reload(): Promise<void>;
  select(path: string): void;
  arrival(path: string): ((move: () => void) => boolean) | undefined;
  reorder(paths: readonly string[]): void;
  choose(): Promise<void>;
  open(path: string): Promise<void>;
  openRequested(path: string): Promise<Project>;
  opened(path: string): Promise<Project | undefined>;
  reopen(path: string): Promise<void>;
  reopening: Accessor<boolean>;
  connected(path: string, generation: number): void;
  reopenClosed(): Promise<void>;
  close(path: string): Promise<void>;
  base(path: string): string | undefined;
  rename(path: string, name: string, base?: string): Promise<{
    path: string;
    name: string;
    revision: number;
  } & ({ status: "acknowledged"; project: Project } | { status: "failed"; error: string } | { status: "unknown"; error: string })>;
};

const openTabSchema = storageSchema("roundup:open-tab", v.string());

const openTabStorage = () => storedValue("roundup:open-tab", openTabSchema);

const tabOrderSchema = storageSchema("roundup:tab-order", v.array(v.string()));

const tabOrderStorage = () => storedValue("roundup:tab-order", tabOrderSchema);

const inOrder = (tabs: OpenTab[], order: readonly string[]): OpenTab[] => {
  const rank = (tab: OpenTab) => {
    const at = order.indexOf(tab.project.path);

    return at === -1 ? order.length : at;
  };

  return [...tabs].sort((a, b) => rank(a) - rank(b));
};

const closeTab = (all: OpenTab[], path: string) => {
  const rest = all.filter((tab) => tab.project.path !== path);

  return { rest, next: rest[Math.max(all.findIndex((tab) => tab.project.path === path) - 1, 0)] };
};

const listedTab = ({ name, path, running }: { name: string; path: string; running: boolean }): OpenTab => (
  { project: { name, path }, exit: running ? null : { code: null }, notRunning: !running, reopenFailure: null, generation: 0 }
);

const openedProject = async (app: App, all: OpenTab[], path: string): Promise<Project | undefined> => {
  const live = all.filter(tab => !tab.exit);
  const exact = live.find(tab => tab.project.path === path);

  if (exact) return exact.project;

  for (const tab of live) {
    if (await app.canonicalProjectPath(tab.project.path) === path) return tab.project;
  }

  return undefined;
};

const stuck: DaemonExit = { code: null, reason: "stuck" };

const isStuck = (thrown: Error): boolean => thrown instanceof RpcError && thrown.code === DAEMON_STUCK;

const folderOf = (path: string): string => path.split("/").filter(Boolean).at(-1) ?? path;

const openOrStuck = async (app: App, path: string): Promise<{ project: Project; exit: DaemonExit | null; refusal?: Error }> => {
  try {
    return { project: await app.openProject(path), exit: null };
  } catch (thrown) {
    if (thrown instanceof Error && isStuck(thrown)) return { project: { path, name: folderOf(path) }, exit: stuck, refusal: thrown };

    throw thrown;
  }
};

const placed = (all: OpenTab[], project: Project, exit: DaemonExit | null, index = all.length): OpenTab[] =>
  all.some((tab) => tab.project.path === project.path)
    ? all.map((tab) => (tab.project.path === project.path ? { ...tab, project, exit, reopenFailure: null, generation: tab.exit && !exit ? tab.generation + 1 : tab.generation } : tab))
    : all.toSpliced(index, 0, { project, exit, reopenFailure: null, generation: 0 });

const notReopened = (tab: OpenTab, message: string, error: Error): OpenTab => {
  if (!tab.exit) return tab;

  return isStuck(error) ? { ...tab, exit: stuck, reopenFailure: null } : { ...tab, reopenFailure: message };
};

export const createProjectsState = (app: App, saved = openTabStorage(), order = tabOrderStorage()): ProjectsState => {
  const [loaded, setLoaded] = createSignal(false);
  const [tabs, setTabs] = createSignal<OpenTab[]>([]);
  const [active, setActive] = createSignal<string | null>(null);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [readFailure, setReadFailure] = createSignal<string | null>(null);

  let renameRevision = 0;
  const renames = new Map<string, { committed: Project; acknowledged: number; remaining: number; pending: Map<number, string> }>();

  const update = (path: string, change: (tab: OpenTab) => OpenTab) => setTabs((all) => all.map((tab) => (tab.project.path === path ? change(tab) : tab)));

  let arriving: { path: string; focus: (move: () => void) => boolean } | null = null;

  const show = (path: string | null) => {
    if (path !== null && path !== active()) {
      arriving = questionPending() || modalOpen() ? null : { path, focus: captureFocus(true) };
    }

    setActive(path);

    if (path !== null) void saved.write(path);
  };

  const read = command(() => untrack(async () => {
    const listed = await retryRead(() => app.projects());

    setTabs(inOrder(listed.map(entry => tabs().find(tab => tab.project.path === entry.path) ?? listedTab(entry)), order.read() ?? []));

    const last = active() ?? saved.read();
    setReadFailure(null);

    setActive(listed.some((entry) => entry.path === last) ? last : (listed.at(-1)?.path ?? null));
  }), { fail: setReadFailure });

  const reload = async () => {
    if (untrack(read.state).kind === "pending") return;

    await read();
    setLoaded(true);
  };

  void reload();

  onCleanup(app.onDaemonExited(({ path, ...exit }) => update(path, ({ notRunning: _, ...tab }) => ({
    ...tab, exit, reopenFailure: null,
    generation: exit.recovery === "connecting" ? tab.generation + 1 : tab.generation,
  }))));

  const closedTabs = createClosedTabs();

  const openPath = (path: string, index?: number) => untrack(async () => {
    const { project, exit, refusal } = await openOrStuck(app, path);
    const known = tabs().some((tab) => tab.project.path === project.path);

    setFailure(null);
    setTabs((all) => placed(all, project, exit, index));

    if (!known && index !== undefined) void order.write(tabs().map(tab => tab.project.path));

    show(project.path);

    if (refusal) throw refusal;

    return project;
  });

  const fail = (message: string, error: Error) => { if (!isStuck(error)) setFailure(message); };

  const choosing = command(() => untrack(async () => {
    const path = await app.chooseProjectPath();

    if (path !== null) await openPath(path);
  }), { fail });

  const opening = command(openPath, { fail });

  const openingRequested = command(openPath, { fail, rethrow: true });
  let reopenTarget = "";

  const reopenCall = command((path: string) => untrack(async () => {
    if (tabs().find(tab => tab.project.path === path)?.exit?.reason === "stuck") await app.stopStuckDaemon(path);

    const project = await app.openProject(path);

    update(path, (tab) => ({ project, exit: tab.exit, reopenFailure: null, generation: tab.generation + 1 }));
  }), { fail: (message, error) => update(reopenTarget, (tab) => notReopened(tab, message, error)) });

  const renaming = command((path: string, name: string, base?: string) => app.renameProject(path, name, base), { fail });

  type Holder = { committed: Project; acknowledged: number };

  const reading = command(() => app.projects());

  const reconcile = async (path: string, revision: number, holder: Holder, error: Error, showName: () => void) => {
    const listed = await reading();

    if (listed.kind === "failed") {
      setFailure(`${plainFailure(error)}; ${plainFailure(listed.error)}`);

      return;
    }

    const project = listed.kind === "applied" ? listed.value.find(entry => entry.path === path) : undefined;

    if (project && revision >= holder.acknowledged) {
      holder.committed = { path: project.path, name: project.name };
      showName();
    }
  };

  const closing = command((path: string) => app.closeProject(path), { fail });

  const reopening = () => reopenCall.state().kind === "pending";

  return {
    opened: path => openedProject(app, tabs(), path),
    loaded,
    tabs,
    active,
    failure: () => readFailure() ?? failure(),
    readFailure,
    reload,
    reopening,
    connected: (path, generation) => update(path, tab => tab.generation === generation && tab.exit?.recovery !== "waiting" ? { project: tab.project, exit: null, reopenFailure: null, generation: tab.generation } : tab),
    arrival: (path) => {
      if (arriving?.path !== path) return undefined;

      const { focus } = arriving;

      arriving = null;

      return focus;
    },
    select: (path) => {
      if (tabs().some((tab) => tab.project.path === path)) show(path);
    },
    reorder: (paths) => {
      const next = inOrder(tabs(), paths);

      setTabs(next);
      void order.write(next.map(tab => tab.project.path));
    },
    choose: async () => {
      await choosing();
    },
    openRequested: async (path) => {
      const known = await openedProject(app, tabs(), path);

      if (known) return { ...known, path };

      const result = await openingRequested(path);

      if (result.kind !== "applied") throw result.error;

      return result.value;
    },
    open: async (path) => {
      await opening(path);
    },
    reopen: async (path) => {
      if (reopening()) return;

      reopenTarget = path;
      await reopenCall(path);
    },
    reopenClosed: async () => {
      const entry = closedTabs.take(tabs().map(tab => tab.project.path));

      if (entry) await opening(entry.path, entry.index);
    },
    close: async (path) => {
      if ((await closing(path)).kind !== "applied") return;

      setFailure(null);

      let closed!: ReturnType<typeof closeTab>;

      setTabs((all) => {
        const index = all.findIndex(tab => tab.project.path === path);

        if (index !== -1) closedTabs.record(path, index);

        return (closed = closeTab(all, path)).rest;
      });

      if (active() === path) {
        if (closed.next) show(closed.next.project.path);
        else setActive(null);
      }
    },
    base: (path) => {
      const project = tabs().find(tab => tab.project.path === path)?.project;

      return project ? (renames.get(path)?.committed.name ?? project.name) : undefined;
    },
    rename: async (path, name, base) => {
      const submission = { path, name, revision: ++renameRevision };
      const before = tabs().find((tab) => tab.project.path === path)?.project;

      if (!before) return { ...submission, status: "failed", error: copy.projectNoLongerOpen };

      const holder = renames.get(path) ?? { committed: before, acknowledged: 0, remaining: 0, pending: new Map<number, string>() };
      renames.set(path, holder);
      holder.remaining++;
      holder.pending.set(submission.revision, name.trim() || folderOf(path));

      const showName = () => {
        const latest = [...holder.pending].filter(([revision]) => revision > holder.acknowledged).at(-1);
        update(path, (tab) => ({ ...tab, project: latest ? { ...holder.committed, name: latest[1] } : holder.committed }));
      };

      showName();

      const renamed = await renaming(path, name, base);

      try {
        if (renamed.kind === "applied") {
          const project = renamed.value;

          holder.pending.delete(submission.revision);

          if (submission.revision > holder.acknowledged) {
            holder.committed = project;
            holder.acknowledged = submission.revision;
          }

          setFailure(null);
          showName();

          return { ...submission, status: "acknowledged", project };
        }

        holder.pending.delete(submission.revision);
        showName();

        const { error } = renamed;

        if (renamed.kind === "failed" && error instanceof RpcError && error.code === -32602) {
          return { ...submission, status: "failed", error: plainFailure(error) };
        }

        await reconcile(path, submission.revision, holder, error, showName);

        return { ...submission, status: renamed.kind === "failed" ? renamed.outcome : "unknown", error: plainFailure(error) };
      } finally {
        holder.remaining--;

        if (holder.remaining === 0) renames.delete(path);
      }
    },
  };
};
