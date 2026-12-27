import "./sheets";
import { StorageRecovery } from "./window/StorageRecovery";
import { createRoot } from "solid-js";
import { render } from "@solidjs/web";
import { App } from "./App";
import { loadChunksOnIdle, loadScrollbars } from "./app/idleChunks";
import { createReducedMotion } from "./app/reducedMotion";
import { createTauriApp, followMaterial } from "./app/tauri";
import { routeWebLinks } from "./app/webLinks";
import { setLinkOpener } from "./pads/boxLines";
import { boxLinkOpener } from "./terminal/boxLink";
import { copy as terminalCopy } from "./terminal/copy";
import { prepareGpuTerminal } from "./terminal/lazyEmulator";
import { applyForkColour } from "./app/forkColour";
import { appLog, logFailure } from "./app/log";
import { copy } from "./app/copy";

const root = document.getElementById("root");

if (!root) throw new Error("index.html has no #root element");

const tauri = createTauriApp();

const capturing = new URLSearchParams(location.search).has("capture");

if (!capturing) void prepareGpuTerminal().catch(error => logFailure(terminalCopy.gpuTerminalLog("gpu_terminal_prepare"), error));

await Promise.all([
  capturing ? undefined : tauri.projects(),
  applyForkColour(tauri, document.documentElement),
]);

if (!capturing) {
  void followMaterial(document.documentElement).catch(error => logFailure(copy.materialFollowLog, error));
}

const reducedMotion = createRoot(() => createReducedMotion((query) => window.matchMedia(query)));

const idle = import.meta.env.VITE_ROUNDUP_IDLE_PERF ? (await import("./perf/idle_run")).createIdleRun(tauri.recordIdleEvidence) : null;

const keystrokes = !import.meta.env.VITE_ROUNDUP_IDLE_PERF && import.meta.env.VITE_ROUNDUP_PERF
  ? await import("./perf/run").then(async ({ createKeystrokeRun, PROBE_STARTED }) => {
      appLog.write(PROBE_STARTED);

      const measured = (await tauri.projects()).at(-1);

      if (!measured) throw new Error("the keystroke run needs a Project open");

      const workload = import.meta.env.VITE_ROUNDUP_PERF_WORKLOAD;

      if (workload && workload !== "flood") {
        const { createFrameRun } = await import("./perf/frame_run");

        return createFrameRun(tauri.forProject(measured.path), workload, measured.path, reducedMotion);
      }

      return createKeystrokeRun(tauri.forProject(measured.path), workload === "flood" ? "flood" : "idle", measured.path, import.meta.env.VITE_ROUNDUP_PERF_GPU === "1");
    })
  : null;

if (!import.meta.env.VITE_ROUNDUP_IDLE_PERF && import.meta.env.VITE_ROUNDUP_PERF) {
  const { createSwitchProbe, SWITCH_PROBE } = await import("./perf/switch");
  const { isOneEngineEnabled, SHOWN_FRAME } = await import("./terminal/lazyEmulator");
  const probe = createSwitchProbe(() => performance.now(), undefined, undefined, undefined, isOneEngineEnabled() ? SHOWN_FRAME : undefined);

  probe.start();
  Object.assign(window, { [SWITCH_PROBE]: probe });
}

const app = keystrokes?.traced(tauri) ?? tauri;

const shared = new URLSearchParams(location.search);

const guest = shared.has("share") ? { link: shared.get("share") ?? "", login: shared.get("login") ?? "", owner: shared.get("owner") ?? "", workstream: shared.get("workstream") ?? "" } : undefined;

routeWebLinks(document, tauri);

setLinkOpener(boxLinkOpener((target) => tauri.openTarget(target)));

if (capturing && tauri.capture) {
  const { CapturePanel } = await import("./todos/CapturePanel");

  render(() => <CapturePanel port={tauri.capture!} />, root);
} else render(() => <StorageRecovery>
  <App guest={guest} app={app} reducedMotion={reducedMotion} clock={Date.now} createEmulator={idle?.createEmulator ?? keystrokes?.createEmulator} observeTerminal={idle?.selected} prepareIdle={idle?.prepare} />
</StorageRecovery>, root);

void keystrokes?.start();

loadChunksOnIdle();

loadScrollbars();
