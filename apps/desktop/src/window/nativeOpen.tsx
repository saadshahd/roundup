import PQueue from "p-queue";
import { plainFailure } from "../app/refusalCopy";
import type { JSX } from "@solidjs/web";
import type * as Solid from "solid-js";
import type { LinkContent } from "@contracts/link/LinkContent";
import { linkCopy } from "./copy";
import { RpcError, type App, type NativeOpen } from "../app/seam";
import type { ProjectsState } from "../state/projects";
import type { ConnectedProject } from "../state/connectedProject";
import { REVEAL_BUBBLE } from "../bubbles/places";
import { captureFocus, returnFocus } from "../keys/focus";
import { inProject, isPlaceLink, isProjectLink, keyOfPath } from "./linkRoute";
import { projectKeyOf } from "../projectLink";
import type { ShelfTab } from "../shelf/frame";
import { isDoor } from "../state/doorNode";

export type OpenRequest = Extract<NativeOpen, { kind: "project" }> | { kind: "link"; url: string; surface?: string | undefined };

const INVALID_PARAMS = -32602;

const linkedSelector = ({ app, projects, connectionOf, fail, leaveSettings }: Pick<Parameters<typeof watchNativeOpen>[0], "app" | "projects" | "connectionOf" | "fail" | "leaveSettings">) =>
  async (listed: readonly { path: string; running: boolean }[], url: string) => {
    const key = new URL(url).searchParams.get("project");

    for (const { path, running } of listed) {
      const own = running
        ? await projectKeyOf(app.forProject(path)).catch(() => null)
        : await app.canonicalProjectPath(path).then(keyOfPath).catch(() => null);

      if (own !== key) continue;

      projects.select(path);
      connectionOf(path)?.settingsView.close(false);
      leaveSettings();
      fail(null);

      return null;
    }

    return [];
  };

export const watchNativeOpen = ({ solid: { createEffect, createSignal, onCleanup, untrack }, app, projects, connectionOf, item, walk, fail, openShelf, leaveSettings }: {
  solid: Pick<typeof Solid, "createEffect" | "createSignal" | "onCleanup" | "untrack">;
  app: App;
  projects: Pick<ProjectsState, "select" | "open" | "active">;
  connectionOf: (path: string) => ConnectedProject | undefined;
  item: (content: LinkContent, fail: (message: string) => void) => JSX.Element;
  walk: (content: Extract<LinkContent, { kind: "pad" }>, path: string, finish: () => void) => JSX.Element;
  fail: (message: string | null, action?: { label: string; run: () => void }) => void;
  openShelf: (tab: ShelfTab) => void;
  leaveSettings: () => void;
}) => {
  const selectLinked = linkedSelector({ app, projects, connectionOf, fail, leaveSettings });
  const origins = new WeakMap<object, { url: string; before: Element | null }>();

  const senderOf = (path: string, before: Element | null) => {
    const rail = connectionOf(path)?.rail;
    const terminal = before?.closest<HTMLElement>("[data-terminal]")?.dataset.terminal;

    if (!rail || terminal === undefined) return null;

    const owner = rail.nodes.find(node => isDoor(node) && node.terminal_id === terminal)?.id ?? rail.terminals().find(candidate => candidate.id === terminal)?.owner;

    return owner !== undefined && owner !== path && rail.nodes.some(node => node.id === owner) ? owner : null;
  };

  const finishWalk = async (path: string, url: string, before: Element | null, name: string) => {
    const project = connectionOf(path);
    const sender = senderOf(path, before);

    project?.drawer.close("key");

    if (!project || sender === null) {
      returnFocus(before);

      return;
    }

    project.rail.select(sender, "open", captureFocus(true));
    await project.app.rpc("message.send", { to: sender, kind: "note", body: linkCopy.walkFinished(name, await inProject(project.app, url)), replyTo: null }).catch(error => fail(error instanceof Error ? plainFailure(error) : String(error)));
  };

  const isWalk = (target: { focus: object }) => {
    const origin = origins.get(target.focus);

    return origin !== undefined && new URL(origin.url).hostname === "walk";
  };

  const bodyOf = (target: { path: string; focus: object }, content: Exclude<LinkContent, { kind: "agent" | "workstream" | "terminal" | "deliverable" }>) => {
    const origin = origins.get(target.focus);

    return content.kind === "pad" && origin && isWalk(target)
      ? walk(content, target.path, () => void finishWalk(target.path, origin.url, origin.before, content.id))
      : item(content, fail);
  };

  const openItem = (open: ConnectedProject, target: { path: string; focus: object }, content: Exclude<LinkContent, { kind: "agent" | "workstream" | "terminal" | "deliverable" }>) => {
    if (content.kind === "pad" && !isWalk(target)) open.padCentre.open(content.id, { heading: content.section?.heading, onLateFailure: fail });
    else open.drawer.open(() => bodyOf(target, content), "key", { kind: content.kind, project: target.path });
  };

  const [linked, setLinked] = createSignal<{ path: string; content: LinkContent; focus: ReturnType<typeof captureFocus> } | null>(null);
  createEffect(() => {
    const target = linked();

    return { target, open: target && connectionOf(target.path) };
  }, ({ target, open }) => untrack(() => {
    if (!target || !open) return;
    const content = target.content;

    if ((content.kind === "agent" || content.kind === "workstream") && target.focus.signal().aborted) {
      setLinked(null);

      return;
    }

    projects.select(target.path);
    open.settingsView.close(false);

    if (content.kind === "deliverable") {
      open.rail.select(null);
      open.showView("made");
      open.selectMade(content.record.id);
    } else if (content.kind === "agent" || content.kind === "workstream") open.rail.select(content.id, "open", target.focus);
    else if (content.kind === "terminal") {
      const owner = open.rail.nodes.find(node => isDoor(node) && node.terminal_id === content.id)?.id
        ?? open.rail.terminals().find(terminal => terminal.id === content.id)?.owner;

      open.rail.select(owner === target.path ? null : owner ?? null);
      queueMicrotask(() => window.dispatchEvent(new CustomEvent(REVEAL_BUBBLE, { detail: content.id })));
    } else {
      openItem(open, target, content);
    }

    setLinked(null);
  }));

  let stopped = false;
  const queue = new PQueue({ concurrency: 1 });
  onCleanup(() => { stopped = true; });

  const closedProject = async (url: string) => {
    const key = URL.canParse(url) ? new URL(url).searchParams.get("project") : null;

    if (key === null) return undefined;

    for (const path of await app.recentProjects()) {
      const canonical = await app.canonicalProjectPath(path).catch(() => null);

      if (canonical !== null && await keyOfPath(canonical) === key) return { path, name: path.split("/").findLast(Boolean) ?? path };
    }

    return undefined;
  };

  const route = async (surface: string | undefined, url: string) => (await import("./place")).createPlaceRoute({ app, projects, connectionOf, openShelf, fail })(surface, url);

  const readFrom = async (running: readonly { path: string }[], url: string, focus: ReturnType<typeof captureFocus>) => {
    const failures: string[] = [];

    for (const project of running) {
      try {
        const content = await app.forProject(project.path).rpc("link.read", { url });

        setLinked({ path: project.path, content, focus });
        fail(null);

        return null;
      } catch (error) {
        if (!(error instanceof Error)) throw error;

        if (error instanceof RpcError && error.data?.kind === "other-project") continue;

        if (error instanceof RpcError && error.code === INVALID_PARAMS) {
          console.warn(linkCopy.notOpened(url, plainFailure(error)));

          return null;
        }

        failures.push(plainFailure(error));
      }
    }

    return failures;
  };

  const read = async (request: OpenRequest, focus: ReturnType<typeof captureFocus>, offer: boolean) => {
    if (stopped) return;

    if (request.kind === "project") {
      await projects.open(request.path);

      return;
    }

    const surface = request.surface;
    const url = surface === undefined ? request.url : await inProject(app.forProject(surface), request.url);

    const listed = (await app.projects()).sort((a, b) => Number(b.path === surface) - Number(a.path === surface));

    const project = isProjectLink(url);
    const failures = project ? await selectLinked(listed, url) : await readFrom(listed.filter(entry => entry.running), url, focus);

    if (failures === null) return;

    if (failures.length === 0) {
      const closed = offer ? await closedProject(url) : undefined;

      if (!closed && project) fail(linkCopy.placeProject(new URL(url).searchParams.get("project") ?? ""));
      else if (!closed) console.warn(linkCopy.notOpened(url, linkCopy.noOwner));
      else fail(linkCopy.closed(closed.name), { label: linkCopy.openProject(closed.name), run: () => void projects.open(closed.path).then(() => { fail(null); open(request, false); }) });
    } else fail([...new Set(failures)].join("; "));
  };

  const open = (request: OpenRequest, offer = true) => {
    if (request.kind === "link" && isPlaceLink(request.url)) return void route(request.surface, request.url).catch(error => fail(String(error)));

    const focus = captureFocus(true);

    if (request.kind === "link") origins.set(focus, { url: request.url, before: document.activeElement });

    void queue.add(() => read(request, focus, offer)).catch(error => { if (!(error instanceof Error)) throw error; fail(plainFailure(error)); });
  };

  const isNativeAnchor = (anchor: HTMLAnchorElement) =>
    anchor.hasAttribute("data-native-link") || /^roundup:\/\//i.test((anchor.getAttribute("href") ?? "").trim());

  const activate = (event: MouseEvent) => {
    const anchor = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>("a[data-native-link], a[href]") : null;

    if (!anchor || event.button !== 0 || !isNativeAnchor(anchor)) return;
    event.preventDefault();
    event.stopPropagation();
    open({ kind: "link", url: anchor.href, surface: anchor.dataset.nativeLink ?? untrack(() => projects.active?.()) ?? undefined });
  };

  document.addEventListener("click", activate, true);
  onCleanup(() => document.removeEventListener("click", activate, true));

  return open;
};
