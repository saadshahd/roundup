import { createEffect, createMemo, createRoot, createSignal, getOwner, mapArray, onCleanup, runWithOwner, untrack, type Accessor } from "solid-js";
import type { ShelfRequest } from "./projectView";
import type { RailNode } from "@contracts/agent/RailNode";
import type { Requested } from "@contracts/project/Requested";
import { RpcError } from "../app/seam";
import { isProjectRequest, type App as AppCalls, type ActionReply, type ActionRequest, type ProjectRequest, type Project } from "../app/seam";
import { projectKeyOf } from "../projectLink";
import { applyConfig } from "../settings/configApply";
import { copy } from "./copy";
import { connectProject } from "./connectedProject";
import type { ConnectedProject, createProjectDrafts } from "./connectedProject";
import type { Clock } from "./clock";
import type { OpenTab } from "./projects";
import { railStorage } from "./railStorage";
import type { Overload } from "./overload";

export type Connection =
  | { kind: "connecting" }
  | { kind: "connected"; open: ConnectedProject }
  | { kind: "failed"; error: Error; last: ConnectedProject | null };

export const connectedOf = (connection: Connection | undefined): ConnectedProject | undefined => {
  if (connection?.kind === "connected") return connection.open;

  return connection?.kind === "failed" ? connection.last ?? undefined : undefined;
};

export const failedOf = (connection: Connection | undefined): Error | undefined =>
  connection?.kind === "failed" && !connection.last ? connection.error : undefined;

export const connectedEntries = (connections: ReadonlyMap<string, Connection>): [string, ConnectedProject][] =>
  [...connections].flatMap(([path, each]) => {
    const open = connectedOf(each);

    return open ? [[path, open]] : [];
  });

type Attempt = { kind: "connected"; open: ConnectedProject } | { kind: "failed"; error: Error } | null;

export type ConnectionDeps = {
  app: AppCalls;
  tabOf: (path: string) => OpenTab | undefined;
  reducedMotion: Accessor<boolean>;
  now: Accessor<number>;
  clock: Clock;
  drafts: ReturnType<typeof createProjectDrafts>;
  onRecovered: (path: string, generation: number) => void;
  onRequested: (request: Requested) => void;
  onOpen: (request: ProjectRequest, signal: AbortSignal) => Promise<ActionReply>;
  configFailure: (path: string, file: string, cause: string) => void;
  watch: (open: ConnectedProject) => () => void;
  active: (path: string) => boolean;
  viewing: (path: string) => boolean;
  open: () => readonly Project[];
  nodes: (path: string) => readonly RailNode[];
  openIn: (path: string, workstream: string) => void;
  overload: Accessor<Overload | null>;
  openShelf: ShelfRequest;
};

const answerLinkRead = async (app: AppCalls, { id, params: { url } }: Extract<ActionRequest, { method: "link.read" }>): Promise<ActionReply> => {
  const key = URL.canParse(url) ? new URL(url).searchParams.get("project") : null;

  try {
    for (const project of (await app.projects()).filter(each => each.running)) {
      if (await projectKeyOf(app.forProject(project.path)).catch(() => null) === key && app.linkRead) return { jsonrpc: "2.0", id, result: await app.linkRead(project.path, url) };
    }

    return { jsonrpc: "2.0", id, error: { code: -32001, message: copy.projectKeyNotOpen(key ?? "") } };
  } catch (failure) {
    if (!(failure instanceof RpcError)) throw failure;

    return { jsonrpc: "2.0", id, error: { code: failure.code, message: failure.message } };
  }
};

const createConnection = (path: string, deps: ConnectionDeps): Accessor<Connection> => {
  const tab = () => deps.tabOf(path);
  const project = untrack(tab)?.project;

  if (!project) return () => ({ kind: "connecting" });

  const owner = getOwner();
  let registration = new AbortController();
  onCleanup(() => registration.abort());
  const exitOf = createMemo(() => tab()?.exit);
  createEffect(exitOf, exit => { if (exit) registration.abort(); });

  const [attempt, setAttempt] = createSignal<Attempt>(null);

  const connect = async (generation: number): Promise<Attempt> => {
    const exit = untrack(tab)?.exit;

    try {
      registration.abort();
      registration = new AbortController();
      const captured = registration;
      const calls = deps.app.forProject(path);

      const open = await connectProject({ ...calls, serveActions: async (answer, invalidated) => {
        await calls.serveActions?.(request => request.method === "link.read" ? answerLinkRead(deps.app, request)
          : isProjectRequest(request)
          ? deps.onOpen(request, captured.signal) : answer(request), () => { captured.abort(); invalidated?.(); });
      } }, project, deps.reducedMotion, deps.now, () => tab()?.generation === generation ? tab()?.exit ?? null : { code: null, recovery: "connecting" }, railStorage(path), deps.drafts(path), () => deps.viewing(path), deps.clock, { app: deps.app, open: deps.open, nodes: deps.nodes, show: deps.openIn, overload: deps.overload }, deps.openShelf, owner);

      if (tab()?.generation !== generation) {
        open.stopTerminalScheme();

        return null;
      }

      if (tab()?.exit === exit) deps.onRecovered(path, generation);

      return { kind: "connected", open };
    } catch (failure) {
      if (!(failure instanceof Error)) throw failure;

      return { kind: "failed", error: failure };
    }
  };

  const generationOf = createMemo(() => tab()?.generation);
  createEffect(generationOf, generation => {
    if (generation === undefined) return;

    let superseded = false;

    return runWithOwner(owner, () => createRoot(dispose => {
      void connect(generation).then(result => { if (!superseded) setAttempt(result); });

      return () => {
        superseded = true;
        dispose();
      };
    }));
  });

  const connection = createMemo<Connection>((previous: Connection = { kind: "connecting" }) => {
    const latest = attempt();

    if (!latest) return previous;

    return latest.kind === "connected" ? latest : { kind: "failed", error: latest.error, last: connectedOf(previous) ?? null };
  });

  const open = createMemo(() => connectedOf(connection()));

  createEffect(open, current => {
    if (!current) return;

    return runWithOwner(owner, () => createRoot(dispose => {
      current.worktrees.watch(() => deps.active(path));
      current.machines.watch(() => deps.active(path));

      return dispose;
    }));
  });

  createEffect(open, current => {
    if (!current) return;

    const config = () => void applyConfig(current.app, (file, cause) => deps.configFailure(path, file, cause));

    config();

    return current.events.subscribe((event) => {
      if (event.name === "project.requested") deps.onRequested(event.data);
      else if (event.name === "config.changed") config();
    });
  });

  createEffect(open, current => {
    if (!current) return;

    return runWithOwner(owner, () => deps.watch(current));
  });

  createEffect(open, current => current?.stopTerminalScheme);

  return connection;
};

export const createConnections = (paths: Accessor<readonly string[]>, deps: ConnectionDeps): Accessor<ReadonlyMap<string, Connection>> => {
  const mapped = mapArray(paths, path => ({ path, connection: createConnection(path, deps) }));

  return createMemo(() => new Map(mapped().map(({ path, connection }) => [path, connection()])));
};
