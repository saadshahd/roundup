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

const Links = lazyOnIdle("links.header", () => import("./catalogue").then(module => module.Links));

export const LinksHeader = (props: { active: () => boolean }) => {
  const { app, rail, project, links, made, padCentre, createIn } = useConnectedProject();
  const [toggled, setToggled] = createSignal<{ revision: string; open: boolean } | null>(null);

  const door = createMemo(() => {
    const node = rail.nodes.find(each => each.id === rail.selected());

    return node && isDoor(node) ? node : undefined;
  });

  const revision = () => {
    const node = door();

    return node ? `${node.status_revision ?? ""}:${node.status?.since ?? ""}:${node.status?.kind ?? ""}` : "";
  };

  const open = () => {
    const kept = toggled();

    return kept && kept.revision === revision() ? kept.open : door()?.status?.kind !== "working";
  };

  const [width, setWidth] = createSignal(Infinity);

  const [header, setHeader] = createSignal<HTMLElement>();

  createEffect(header, el => {
    if (!el || typeof ResizeObserver === "undefined") return;

    const observer = new ResizeObserver(() => setWidth(el.parentElement?.clientWidth || Infinity));

    queueMicrotask(() => { if (el.parentElement) observer.observe(el.parentElement); });

    return () => observer.disconnect();
  });

  const pads = usePadList();

  const shown = (id: string) => {
    const workstream = resolvedWorkstream(rail.nodes, id);

    const needing = pads.pads().filter(pad => {
      deep(pad);

      return workstream !== null && pad.home === workstream && pad.need;
    }).map((pad): MadeItem => ({ kind: "pad", id: pad.name, title: pad.name }));

    return [...made.read(id).filter(item => item.kind !== "pad"), ...needing];
  };

  const env = {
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
      else void openDeliverable(app, project.path, item.id).then(cause => { if (cause && agent) made.refresh(agent); }, logFailureAs(copy.openDeliverableLog, undefined));
    },
    file: (path: string, line?: number) => void app.openInEditor(path, line).catch(logFailureAs(copy.openFileLog, undefined)),
    open: (url: string) => void app.openTarget({ kind: "url", url }).catch(logFailureAs(copy.openLinkLog, undefined)),
  };

  return (
    <Show when={appSettings().linksHeader && props.active() && door()}>
      {node => (
        <Loading on={open()}><div ref={setHeader} class="links-header" role="group" aria-label={copy.region} data-open={open() ? "" : undefined} data-agent={node().id}>
          <Show when={open()}><Links set={links.read(node().id)} made={shown(node().id)} width={width()} env={env} /></Show>
          <IconButton class="links-handle" aria-label={open() ? copy.collapse : copy.expand} aria-expanded={open() ? "true" : "false"} onClick={() => setToggled({ revision: revision(), open: !open() })}>
            <Show when={open()} fallback={<ChevronDown size={14} aria-hidden="true" />}><ChevronUp size={14} aria-hidden="true" /></Show>
          </IconButton>
        </div></Loading>
      )}
    </Show>
  );
};
