import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { feedbackFactsSchema, menuBarActionSchema, claudeBinarySchema, opencodeBinarySchema, ghStatusSchema, nativeOpenSchema, captureActionSchema, captureStateSchema, projectPageSchema } from "./seam";
import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import type { InvokeArgs, InvokeOptions } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open, save } from "@tauri-apps/plugin-dialog";
import * as v from "valibot";
import type { Event as DaemonEvent } from "@contracts/Event";
import { methodNotFoundMessage } from "./contractMatch";
import { actionRequestSchema, appSettingsPageSchema, updateFactsSchema, earlierVersionsSchema, updateProgressSchema, stateAlertClickedSchema, daemonExitedSchema, INTERNAL_CODE, listedProjectSchema, projectSchema, retryRead, rpcFailureSchema, RpcError } from "./seam";
import { copy } from "./copy";
import type { App, ForkListed, CaptureAction, CaptureState, OutputMessage, Unsubscribe } from "./seam";

const METHOD_NOT_FOUND = -32601;

const parseFailure = v.safeParser(rpcFailureSchema);

/**
 * Every request the adapter makes into Tauri goes through here, so a failure reaches the webview as an RpcError:
 * a command rejects with `{code, message}`; the dialog, window and event plugins reject with a plain string,
 * which becomes INTERNAL. Anything else thrown inside `work` (a malformed answer) is INTERNAL with its message.
 */
const guarded = async <Result>(work: () => Promise<Result>): Promise<Result> => {
  try {
    return await work();
  } catch (raw) {
    const failure = parseFailure(raw);

    throw failure.success
      ? new RpcError(failure.output.code, failure.output.message, failure.output.data)
      : new RpcError(INTERNAL_CODE, raw instanceof Error ? raw.message : String(raw));
  }
};

/**
 * The type argument is trusted, not checked, so use it only for `rpc` and `subscribe`: their types are
 * generated from the Daemon's own Rust types, so a mismatch is a contract bug, not bad input.
 */
const command = <Result>(name: string, args: InvokeArgs): Promise<Result> =>
  guarded(() => invoke<Result>(name, args));

/** For the hand-written App seam types: the answer is parsed, and a malformed one is an INTERNAL RpcError. */
const parsedCommand = <Schema extends v.GenericSchema>(
  schema: Schema,
  name: string,
  args: InvokeArgs,
  options?: InvokeOptions,
): Promise<v.InferOutput<Schema>> => guarded(async () => v.parse(schema, await invoke(name, args, options)));

// The bytes are the request body and the type a header, so a screenshot is not sent as a JSON list.
const savePastedImage: App["savePastedImage"] = ({ type, bytes }) =>
  parsedCommand(v.string(), "save_pasted_image", bytes, { headers: { type } });

/** U7659a: the dropped file's path crosses and the copy's path returns. */
const saveDroppedImage = (path: string): Promise<string> => parsedCommand(v.string(), "save_dropped_image", { path });

const imageCommands = { savePastedImage, saveDroppedImage };

const updateCommands = {
  checkUpdates: () => command<void>("check_updates", {}),
  lookForUpdates: (on: boolean) => command<void>("look_for_updates", { on }),
  installUpdate: () => command<void>("install_update", {}),
  earlierVersions: () => parsedCommand(earlierVersionsSchema, "earlier_versions", {}),
  installEarlierVersion: (version: string) => command<void>("install_earlier_version", { version }),
};

/**
 * A listener is a read: it retries, and a stop called before the registration resolves releases it once it does.
 * An exhausted retry reaches `fail` once, since no caller can act on it.
 */
const subscribe = (start: () => Promise<() => void>, fail: (cause: string) => void = cause => console.warn(cause), registered?: () => void): Unsubscribe => {
  let stopped = false;

  const stop = retryRead(() => guarded(start)).then(release => {
    if (!stopped) registered?.();

    return release;
  }).catch((error: Error) => {
    fail(error.message);

    return () => {};
  });

  return () => {
    stopped = true;
    void stop.then(release => release());
  };
};

const captureOff = (cause: string) => console.warn(copy.captureOff(cause));

/** The App log line is fire-and-forget; the caller falls back to the console. */
export const writeAppLog = (level: number, message: string): Promise<void> =>
  invoke<void>("plugin:log|log", { level, message, location: "roundup" });

/** U5984b, PA21: the WebView URL of a local picture file; the asset protocol serves the files its scope allows. */
export const pictureUrl = (path: string): string => convertFileSrc(path);

/** The reset location comes from the invoking webview's native storage configuration. */
export const webviewDataPath = (): Promise<string> =>
  parsedCommand(v.string(), "plugin:window-bar|webview_data_path", {});

/**
 * Tauri types the drop point as physical pixels, but wry on macOS passes the NSView's points through unscaled
 * (`wkwebview/drag_drop.rs`, `draggingLocation`; `tauri-runtime-wry` wraps them in `PhysicalPosition` as they are),
 * which already are CSS pixels. Other platforms report physical pixels, so only they divide by the ratio.
 */
const dropScale = (platform: string, ratio: number): number => (/mac/i.test(platform) ? 1 : ratio);

/** The webview lays out in CSS pixels; `ratio` is the divisor the platform's drop point needs. */
export const tauriFileDrop = (
  webview: () => Pick<ReturnType<typeof getCurrentWebview>, "onDragDropEvent">,
  ratio: () => number,
): App["onFileDrop"] => (listener) =>
  subscribe(() =>
    webview().onDragDropEvent(({ payload }) => {
      if (payload.type === "leave") {
        listener({ phase: "leave", paths: [], x: 0, y: 0 });

        return;
      }

      const scale = ratio() || 1;

      listener({
        phase: payload.type === "drop" ? "drop" : "over",
        paths: payload.type === "drop" ? payload.paths : [],
        x: payload.position.x / scale,
        y: payload.position.y / scale,
      });
    }),
  );

const binaryFacts = {
  claudeBinary: () => parsedCommand(v.nullable(claudeBinarySchema), "claude_binary", {}),
  opencodeBinary: () => parsedCommand(v.nullable(opencodeBinarySchema), "opencode_binary", {}),
  ghStatus: () => parsedCommand(v.nullable(ghStatusSchema), "gh_status", {}),
};

const endCommands = {
  closeProject: (path: string) => command<void>("close_project", { path }),
  stopStuckDaemon: (path: string) => command<void>("stop_stuck_daemon", { path }),
};

export const createTauriApp = (): App => {
  const answerers = new Map<string, { token: string; invalidate: () => void }>();
  // A replaced Terminal subscription cannot deliver bytes or stop its replacement.
  const selections = new Map<string, object>();

  type CaptureRequest =
    | { kind: "configure"; chord: string | null }
    | { kind: "show" | "dismiss" }
    | { kind: "publish"; snapshot: CaptureState }
    | { kind: "act"; action: CaptureAction };

  const captureControl = (request: CaptureRequest) => command<void>("plugin:capture-panel|control", { request });

  const app: App = {
    onNativeOpen: (listener, fail) => subscribe(async () => {
      let active = true;
      const channel = new Channel<unknown>(message => { if (active) listener(v.parse(nativeOpenSchema, message)); });
      await command<void>("native_open", { channel });

      return () => { active = false; };
    }, fail),
    capture: /mac/i.test(navigator.platform) ? {
      configure: press => captureControl({ kind: "configure", chord: press?.replace("meta+", "super+").replace("ctrl+", "control+") ?? null }),
      show: () => captureControl({ kind: "show" }),
      dismiss: () => captureControl({ kind: "dismiss" }),
      publish: snapshot => captureControl({ kind: "publish", snapshot }),
      act: action => captureControl({ kind: "act", action }),
      onRequested: listener => subscribe(() => listen("capture-requested", listener), captureOff),
      onAction: listener => subscribe(() => listen("capture-action", event => listener(v.parse(captureActionSchema, event.payload))), captureOff),
      onState: (listener, registered) => subscribe(() => listen("capture-state", event => listener(v.parse(captureStateSchema, event.payload))), captureOff, registered),
    } : undefined,
    writeClipboardText: (text) => guarded(() => writeText(text)),
    askRemoval: question => parsedCommand(v.picklist(["this", "all", "cancel"]), "ask_removal", { question }),
    ask: question => parsedCommand(v.object({ accepted: v.boolean(), suppressed: v.boolean() }), "ask_question", { question }),
    recentProjects: () => parsedCommand(v.array(v.string()), "recent_projects", {}),
    ...binaryFacts,
    projects: () => parsedCommand(v.array(listedProjectSchema), "projects", {}),
    openProject: (path) => parsedCommand(projectSchema, "open_project", { path }),
    linkRead: (path, url) => parsedCommand(v.looseObject({}), "link_read", { path, url }),
    canonicalProjectPath: path => parsedCommand(v.string(), "canonical_project_path", { path }),
    ...endCommands,
    renameProject: (path, name, base) => parsedCommand(projectSchema, "rename_project", base === undefined ? { path, name } : { path, name, base }),
    chooseProjectPath: () => guarded(() => open({ directory: true, multiple: false })),
    chooseSavePath: (suggestedName) => guarded(() => save({ defaultPath: suggestedName })),
    setDockBadge: (count) => guarded(() => getCurrentWindow().setBadgeCount(count === 0 ? undefined : count)),
    showWindow: () => guarded(async () => {
      const window = getCurrentWindow();

      await window.unminimize();
      await window.show();
      await window.setFocus();
    }),
    setMenuBar: menu => command<void>("set_menu_bar", { menu }),
    onMenuBarAction: listener => subscribe(() => listen("menu-bar-action", event => listener(v.parse(menuBarActionSchema, event.payload)))),
    stateAlert: async (alert) => {
      await command("state_alert", { request: alert });
    },
    onStateAlertClicked: (listener) => subscribe(() => listen("state-alert-clicked", event => listener(v.parse(stateAlertClickedSchema, event.payload).agent))),
    setWindowTitle: (title) => command<void>("plugin:window-bar|set_window_title", { title }),
    dragWindow: () => command<void>("plugin:window-bar|drag_window", {}),
    zoomWindow: () => command<void>("plugin:window-bar|zoom_window", {}),
    feedbackFacts: () => parsedCommand(feedbackFactsSchema, "feedback_facts", {}),
    openTarget: async (target, editor) => {
      await command("open_target", { target, editor: editor || undefined });
    },
    listEditors: () => parsedCommand(v.array(v.object({ id: v.string(), name: v.string() })), "list_editors", {}),
    updates: () => parsedCommand(updateFactsSchema, "updates", {}),
    updateCore: () => parsedCommand(updateFactsSchema, "update_core", {}),
    onUpdatesChanged: (listener) => subscribe(() => listen("updates-changed", event => listener(v.parse(updateFactsSchema, event.payload)))),
    onUpdateProgress: (listener) => subscribe(() => listen("update-progress", event => listener(v.parse(updateProgressSchema, event.payload)))),
    showContextMenu: (items, x, y) => parsedCommand(v.nullable(v.string()), "show_context_menu", { items, x, y }),
    openInEditor: (path, line, editor) => command<void>("open_in_editor", { path, line, editor: editor || undefined }),
    ...imageCommands,
    ...updateCommands,
    onFileDrop: tauriFileDrop(getCurrentWebview, () => dropScale(navigator.platform, window.devicePixelRatio)),
    selectProjectMenu: (path, items) => command("select_project_menu", { path, items }),
    onProjectPage: (listener) => subscribe(() => listen("open-project-page", event => listener(v.parse(projectPageSchema, event.payload)))),
    forkBranch: () => parsedCommand(v.string(), "fork_branch", {}),
    forkColour: () => parsedCommand(v.nullable(v.picklist(["red", "orange", "amber", "green", "teal", "blue", "violet", "pink"])), "fork_colour", {}),
    forkMake: async (params) => {
      await command("fork_make", params);
    },
    forkList: () => parsedCommand(v.array(v.object({ path: v.string(), name: v.string(), colour: v.picklist(["red", "orange", "amber", "green", "teal", "blue", "violet", "pink"]), collides: v.nullable(v.string()) })), "fork_list", {}),
    forkRename: async (path, name) => {
      await command("fork_rename", { path, name });
    },
    forkRecolour: async (path, colour) => {
      await command("fork_recolour", { path, colour });
    },
    onForkSheet: (listener) => subscribe(() => listen("open-fork-sheet", listener)),
    onFeedback: (listener) => subscribe(() => listen("open-feedback", listener)), onDockReopen: (listener) => subscribe(() => listen("dock-reopen", listener)),
    onAppSettings: (listener) => subscribe(() => listen("open-app-settings", event => listener(v.parse(appSettingsPageSchema, event.payload) ?? null))),
    onDaemonExited: (listener) =>
      subscribe(() => listen("daemon-exited", (event) => listener(v.parse(daemonExitedSchema, event.payload)))),
    forProject: (path) => ({
      ...app,
      rpc: async (method, params) => {
        try {
          return await command("rpc", { path, method, params });
        } catch (failure) {
          throw failure instanceof RpcError && failure.code === METHOD_NOT_FOUND
            ? new RpcError(failure.code, methodNotFoundMessage(method))
            : failure;
        }
      },
      subscribe: (onEvent, params) => parsedCommand(v.number(), "subscribe", { path, channel: new Channel<DaemonEvent>(onEvent), params: params ?? null }),
      serveActions: async (answer, invalidated) => {
        answerers.get(path)?.invalidate();
        const registration = crypto.randomUUID();
        const invalidate = () => { invalidated?.(); };

        answerers.set(path, { token: registration, invalidate });

        const channel = new Channel<unknown>(message => {
          if (v.is(v.object({ method: v.literal("action.closed") }), message)) {
            invalidate();

            return;
          }

          const request = v.safeParse(actionRequestSchema, message);

          if (request.success && answerers.get(path)?.token === registration) void answer(request.output).then(async line => {
            if (answerers.get(path)?.token === registration) await command("action_answer", { path, registration, line });
          });
        });

        await command("action_serve", { path, registration, channel });
      },
      selectOutput: async (id, listener) => {
        const key = JSON.stringify([path, id]);
        const token = {};

        // Raw bodies arrive as ArrayBuffer and are passed on as the same bytes; only a gap is a JSON message.
        const channel = new Channel<ArrayBuffer | Extract<OutputMessage, { gap: unknown }>>((message) => {
          if (selections.get(key) !== token) return;

          listener("gap" in message ? message : new Uint8Array(message));
        });

        selections.set(key, token);

        try {
          const offset = await command<number>("terminal_output", { path, id, channel });

          return {
            offset,
            consumed: (consumed) => { if (selections.get(key) === token) void command("terminal_output_consumed", { path, id, offset: consumed }); },
            release: async () => {
              if (selections.get(key) !== token) return;

              selections.delete(key);
              await command("terminal_output_stop", { path, id });
            },
          };
        } catch (failure) {
          if (selections.get(key) === token) selections.delete(key);

          throw failure;
        }
      },
    }),
  };

  if (import.meta.env.VITE_ROUNDUP_IDLE_PERF) app.recordIdleEvidence = async record => {
    await parsedCommand(v.null(), "record_idle_evidence", { record });
  };

  return app;
};

/** Reveal material only after the native window confirms it; a missing capability stays opaque. */
export const followMaterial = async (root: HTMLElement): Promise<() => void> => {
  const apply = (enabled: boolean) => root.toggleAttribute("data-native-material", enabled);
  let changed = false;

  const release = await listen("native-material", event => {
    changed = true;
    apply(v.parse(v.boolean(), event.payload));
  });

  try {
    const initial = v.parse(v.boolean(), await invoke("plugin:window-bar|native_material"));

    if (!changed) apply(initial);
  } catch (error) {
    release();
    root.removeAttribute("data-native-material");
    throw error;
  }

  return () => { release(); root.removeAttribute("data-native-material"); };
};

export { invoke as invokeTauri } from "@tauri-apps/api/core";

export { listen as listenTauri, type UnlistenFn } from "@tauri-apps/api/event";
