import "./styles.css";
import ChevronDown from "@lucide/solid/icons/chevron-down";
import ChevronUp from "@lucide/solid/icons/chevron-up";
import { createEffect, createMemo, createSignal, deep, Loading, Show } from "solid-js";
import { usePadList } from "../pads/padList";
import { isDoor } from "../state/doorNode";
import { resolvedWorkstream } from "../state/railTopology";
import type { MadeItem } from "@contracts/links/MadeItem";
import { openDeliverable } from "../ask/openDeliverable";
import { useConnectedProject } from "../state/connectedProject";
import { IconButton } from "../ui/IconButton";
import { lazyOnIdle } from "../app/idleChunks";
import { copy } from "./copy";
import { logFailureAs } from "../app/log";
import { appSettings } from "../settings/preferences";

// The spec renderer and its schema library load after the first paint.
const Links = lazyOnIdle("links.header", () => import("./catalogue").then(module => module.Links));

/**
 * LH6 to LH10: the links header, laid over the top edge of the shown Agent's Terminal (Pane's `header`), out of the layout flow, so it
 * never resizes the Terminal. It collapses to a thin handle while the Agent's Status is working and shows in full on any other Kind;
 * the user's toggle holds until the Status revision changes. It opens nothing but on a click.
 */
export const LinksHeader = (props: { active: () => boolean }) => {
  const { app, rail, project, links, made, padCentre, createIn } = useConnectedProject();
  const [toggled, setToggled] = createSignal<{ revision: string; open: boolean } | null>(null);

  const door = createMemo(() => {
    const node = rail.nodes.find(each => each.id === rail.selected());

    return node && isDoor(node) ? node : undefined;
  });

  // A Status with no revision yet (a starting row) is told apart by the time it began.
  const revision = () => {
    const node = door();

    return node ? `${node.status_revision ?? ""}:${node.status?.since ?? ""}:${node.status?.kind ?? ""}` : "";
  };

  const open = () => {
    const kept = toggled();

    return kept && kept.revision === revision() ? kept.open : door()?.status?.kind !== "working";
  };

  // LH13: the header is one row inside the inset, so the icons that do not fit the pane's width fold into the count.
  const [width, setWidth] = createSignal(Infinity);

  const [header, setHeader] = createSignal<HTMLElement>();

  createEffect(header, el => {
    if (!el || typeof ResizeObserver === "undefined") return;

    // The ref runs before the element is attached, so its pane is read a microtask later.
    const observer = new ResizeObserver(() => setWidth(el.parentElement?.clientWidth || Infinity));

    queueMicrotask(() => { if (el.parentElement) observer.observe(el.parentElement); });

    return () => observer.disconnect();
  });

  const pads = usePadList();

  // PA15: a Pad shows while it holds an open need, whoever made it; the files are the Daemon's made list (LH19).
  const shown = (id: string) => {
    const workstream = resolvedWorkstream(rail.nodes, id);

    const needing = pads.pads().filter(pad => {
      deep(pad);

      return workstream !== null && pad.home === workstream && pad.need;
    }).map((pad): MadeItem => ({ kind: "pad", id: pad.name, title: pad.name }));

    return [...made.read(id).filter(item => item.kind !== "pad"), ...needing];
  };

  const env = {
    // LH26: the Daemon names the folder; the App sends it no path.
    editor: () => {
      const id = door()?.id;

      if (id) void app.rpc("agent.dir", { id }).then(({ path }) => app.openInEditor(path)).catch(logFailureAs(copy.openAgentDirectoryLog, undefined));
    },
    terminal: () => {
      const id = door()?.id;

      if (id) createIn("terminal", id);
    },
    made: (item: { kind: "pad" | "file"; id: string }) => {
      const agent = door()?.id;

      if (item.kind === "pad") padCentre.open(item.id);
      // LH22: a file opens as Made opens a Deliverable (DV5); a gone one shows no error and the list is read again.
      else void openDeliverable(app, project.path, item.id).then(cause => { if (cause && agent) made.refresh(agent); }, logFailureAs(copy.openDeliverableLog, undefined));
    },
    // LH28: the path is the Daemon's resolved one; the editor opens at its line as the Changes view's E key does.
    file: (path: string, line?: number) => void app.openInEditor(path, line).catch(logFailureAs(copy.openFileLog, undefined)),
    open: (url: string) => void app.openTarget({ kind: "url", url }).catch(logFailureAs(copy.openLinkLog, undefined)),
  };

  return (
    <Show when={appSettings().linksHeader && props.active() && door()}>
      {node => (
        // The header waits for its icons, so it shows whole.
        <Loading><div ref={setHeader} class="links-header" role="group" aria-label={copy.region} data-open={open() ? "" : undefined} data-agent={node().id}>
          <Show when={open()}><Links set={links.read(node().id)} made={shown(node().id)} width={width()} env={env} /></Show>
          <IconButton class="links-handle" aria-label={open() ? copy.collapse : copy.expand} aria-expanded={open() ? "true" : "false"} onClick={() => setToggled({ revision: revision(), open: !open() })}>
            <Show when={open()} fallback={<ChevronDown size={14} aria-hidden="true" />}><ChevronUp size={14} aria-hidden="true" /></Show>
          </IconButton>
        </div></Loading>
      )}
    </Show>
  );
};
