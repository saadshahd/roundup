import Hourglass from "@lucide/solid/icons/hourglass";
import { Loading, onCleanup, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Bubbles } from "../bubbles/Bubbles";
import { lazyOnIdle } from "../app/idleChunks";
import { copy } from "./copy";
import { InProject } from "./InProject";
import { BlockedFailure } from "../ink/MountedLine";
import { captureActions } from "../keys/registry";
import { ProjectSettingsView } from "../rail/ProjectSettings";
import { ResourceStrip } from "../resources/ResourceStrip";
import type { ConnectedProject } from "../state/connectedProject";
// The panel loads later; its look ships with the first load.
import "../extensions/styles.css";
import { registerBubbleCutoutStack } from "../terminal/nativeBubbleCutout";
import type { createProjectPanes } from "../terminal/ProjectPanes";

const ExtensionCentre = lazyOnIdle("extension.centre", () => import("../extensions/Panel").then(module => module.ExtensionCentre));

/** U7155a: the centre of a Project view; the kept Panes sit in `panes`, and `children` mount around them once the Project is connected. */
export const ProjectCentre = (props: {
  panes: ReturnType<typeof createProjectPanes>;
  open: ConnectedProject | undefined;
  failure: Error | undefined;
  retry: () => void;
  children: JSX.Element;
}) => {
  let stack: HTMLDivElement | null = null;
  let area: HTMLDivElement | null = null;

  const syncCutoutRefs = () => { if (stack) registerBubbleCutoutStack(stack, area); };

  onCleanup(() => { registerBubbleCutoutStack(null); });

  return (
    <div class="centre-stack" ref={(el) => { stack = el; syncCutoutRefs(); }}>
      <div class="project-center-area" ref={(el) => { area = el; syncCutoutRefs(); }}>
      <div class="project-center-content" inert={props.open?.settingsView.open()} style={{ visibility: props.open?.settingsView.open() ? "hidden" : "visible" }}>
        <div class="pane-stack">{props.panes.view()}<InProject open={props.open}>{() => <Loading><ExtensionCentre /></Loading>}</InProject></div>
        <InProject open={props.open}>{() => props.children}</InProject>
      </div>
      <InProject
        open={props.open}
        failure={props.failure}
        failed={failure => <div class="project-pending"><BlockedFailure message={failure.message} recover={{ run: props.retry }} /></div>}
        pending={<div class="project-pending"><div role="img" aria-label={copy.loadingProject} class="light" style={{ padding: "var(--space-4)" }}><Hourglass class="icon" aria-hidden="true" /></div></div>}
      >
        {() => <ProjectSettingsView />}
      </InProject>
    </div>
    <InProject open={props.open}>
      {(open) => (
        <>
          <Show when={props.panes.screensOf(open.project.path)}>{(shared) => <Bubbles screens={shared()} />}</Show>
          <ResourceStrip />
        </>
      )}
    </InProject>
  </div>
  );
};
