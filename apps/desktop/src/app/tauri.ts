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
import { readStream } from "./pageStream";
import type { App, CaptureAction, CaptureState, OutputMessage, Unsubscribe } from "./seam";

const METHOD_NOT_FOUND = -32601;

const parseFailure = v.safeParser(rpcFailureSchema);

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

const command = <Result>(name: string, args: InvokeArgs): Promise<Result> =>
  guarded(() => invoke<Result>(name, args));

const parsedCommand = <Schema extends v.GenericSchema>(
  schema: Schema,
  name: string,
  args: InvokeArgs,
  options?: InvokeOptions,
): Promise<v.InferOutput<Schema>> => guarded(async () => v.parse(schema, await invoke(name, args, options)));

const savePastedImage: App["savePastedImage"] = ({ type, bytes }) =>
  parsedCommand(v.string(), "save_pasted_image", bytes, { headers: { type } });

const saveDroppedImage = (path: string): Promise<string> => parsedCommand(v.string(), "save_dropped_image", { path });

const imageCommands = { savePastedImage, saveDroppedImage };

const updateCommands = {
  checkUpdates: () => command<void>("check_updates", {}),
  lookForUpdates: (on: boolean) => command<void>("look_for_updates", { on }),
  installUpdate: () => command<void>("install_update", {}),
  earlierVersions: () => parsedCommand(earlierVersionsSchema, "earlier_versions", {}),
  installEarlierVersion: (version: string) => command<void>("install_earlier_version", { version }),
};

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

const ERROR_LEVEL = 5;

const streamFailed = (cause: unknown): void => {
  const failure = `a stream to the window failed: ${cause instanceof Error ? cause.message : String(cause)}`;

  writeAppLog(ERROR_LEVEL, failure).catch(() => console.warn(failure));
};

const streamed = async <Result, Message>(
  start: (stream: string) => Promise<Result>,
  onMessage: (message: Message) => void,
): Promise<Result> => {
  const stream = crypto.randomUUID();
  const started = await start(stream);

  void readStream(batch => command<ArrayBuffer>("stream_read", { stream, batch }), onMessage, streamFailed);

  return started;
};

const captureOff = (cause: string) => console.warn(copy.captureOff(cause));

export const writeAppLog = (level: number, message: string): Promise<void> =>
  invoke<void>("plugin:log|log", { level, message, location: "roundup" });

export const pictureUrl = (path: string): string => convertFileSrc(path);

export const webviewDataPath = (): Promise<string> =>
  parsedCommand(v.string(), "plugin:window-bar|webview_data_path", {});

const dropScale = (platform: string, ratio: number): number => (/mac/i.test(platform) ? 1 : ratio);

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
    pathHome: homes => parsedCommand(v.nullable(v.string()), "path_home", { homes }),
    listEditors: () => parsedCommand(v.array(v.object({ id: v.string(), name: v.string() })), "list_editors", {}),
    updates: () => parsedCommand(updateFactsSchema, "updates", {}),
    updateCore: () => parsedCommand(updateFactsSchema, "update_core", {}),
    onFactsChanged: (listener) => subscribe(() => listen("facts_changed", () => listener())),
    onUpdatesChanged: (listener) => subscribe(() => listen("updates-changed", event => listener(v.parse(updateFactsSchema, event.payload)))),
    onUpdateProgress: (listener) => subscribe(() => listen("update-progress", event => listener(v.parse(updateProgressSchema, event.payload)))),
    showContextMenu: (items, x, y) => parsedCommand(v.nullable(v.string()), "show_context_menu", { items, x, y }),
    openInEditor: (path, line, editor) => command<void>("open_in_editor", { path, line, editor: editor || undefined }),
    ...imageCommands,
    ...updateCommands,
    onFileDrop: tauriFileDrop(getCurrentWebview, () => dropScale(navigator.platform, window.devicePixelRatio)),
    selectProjectMenu: (path, items) => command("select_project_menu", { path, items }),
    onProjectPage: (listener) => subscribe(() => listen("open-project-page", event => listener(v.parse(projectPageSchema, event.payload)))),
    forkColour: () => parsedCommand(v.nullable(v.picklist(["red", "orange", "amber", "green", "teal", "blue", "violet", "pink"])), "fork_colour", {}),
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
      subscribe: (onEvent, params) => streamed(
        stream => parsedCommand(v.number(), "subscribe", { path, stream, params: params ?? null }),
        onEvent,
      ),
      serveActions: async (answer, invalidated) => {
        answerers.get(path)?.invalidate();
        const registration = crypto.randomUUID();
        const invalidate = () => { invalidated?.(); };

        answerers.set(path, { token: registration, invalidate });

        await streamed(stream => command("action_serve", { path, registration, stream }), message => {
          if (v.is(v.object({ method: v.literal("action.closed") }), message)) {
            invalidate();

            return;
          }

          const request = v.safeParse(actionRequestSchema, message);

          if (request.success && answerers.get(path)?.token === registration) void answer(request.output).then(async line => {
            if (answerers.get(path)?.token === registration) await command("action_answer", { path, registration, line });
          });
        });
      },
      selectOutput: async (id, listener, view) => {
        const key = JSON.stringify([path, id]);
        const token = {};

        selections.set(key, token);

        try {
          const offset = await streamed(
            stream => command<number>("terminal_output", { path, id, stream, ...view && { view: true, line: view.line } }),
            (message: OutputMessage) => { if (selections.get(key) === token) listener(message); },
          );

          return {
            offset,
            consumed: (consumed) => { if (selections.get(key) === token) void command("terminal_output_consumed", { path, id, offset: consumed }); },
            scroll: async (line) => { if (selections.get(key) === token) await command("terminal_scroll", { path, id, line }); },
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
