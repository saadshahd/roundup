import type { BoardItem } from "@contracts/board/BoardItem";
import type { LibraryItems } from "@contracts/board/LibraryItems";
import { appDark, followAppAppearance } from "../settings/preferences";
import { followPlace } from "../ui/followPlace";
import { actorColours, itemToElement, versionOf } from "./excalidraw";
import type { BoardElement, ShownElement } from "./excalidraw";
import { canvasControls, once, type EscapeOutcome, type LeftToEnd } from "./escape";

type ExcalidrawHandle = {
  refresh(): void;
  updateScene(scene: { elements?: readonly BoardElement[]; collaborators?: Map<string, Highlight>; appState?: { selectedElementIds: Record<string, boolean> }; captureUpdate?: "NEVER" }): void;
  getAppState(): LeftToEnd;
  toggleSidebar(options: { name: string; force: boolean }): boolean;
};

type Highlight = { username: string; selectedElementIds: Record<string, boolean>; color: { background: string; stroke: string } };

export type CanvasGesture = {
  selectedElementIds?: Record<string, boolean>;
  scrollX?: number;
  scrollY?: number;
  zoom?: { value: number };
  newElement?: unknown;
  multiElement?: unknown;
  editingTextElement?: unknown;
  resizingElement?: unknown;
  selectedElementsAreBeingDragged?: boolean;
  isResizing?: boolean;
  isRotating?: boolean;
};

export type BoardLibrary = {
  load(): Promise<LibraryItems>;
  save(data: LibraryItems): Promise<void>;
};

export type BoardCanvasProps = {
  initialData: { elements: BoardElement[]; scrollToContent: boolean };
  theme: "light" | "dark";
  UIOptions: { canvasActions: Record<string, boolean>; tools: { image: boolean } };
  onChange(elements: readonly BoardElement[], appState?: CanvasGesture): void;
  onPointerUpdate?(payload: { button: "down" | "up" }): void;
  excalidrawAPI(api: ExcalidrawHandle): void;
  library: BoardLibrary;
};

type MountedRoot = {
  render(props: BoardCanvasProps): void;
  unmount(): void;
};

type BoardCanvasApi = {
  mount(host: HTMLElement): MountedRoot;
  restoreElements(elements: readonly ShownElement[]): BoardElement[];
  exportSvg(elements: readonly BoardElement[]): Promise<string>;
};

const bundledCanvas = async (): Promise<BoardCanvasApi> => {
  const [{ createElement, useState }, { createRoot }, module] = await Promise.all([
    import("react"),
    import("react-dom/client"),
    import("@excalidraw/excalidraw"),
    import("@excalidraw/excalidraw/index.css"),
  ]);

  const Canvas = ({ library, ...props }: BoardCanvasProps) => {
    const [api, setApi] = useState<ExcalidrawHandle | null>(null);

    // SAFETY: the handle is Excalidraw's own imperative API, and LibraryItems is its persisted library form.
    module.useHandleLibrary({ excalidrawAPI: api as never, adapter: library as never });

    // SAFETY: BoardCanvasProps is a strict subset of Excalidraw's props and callback signatures.
    return createElement(module.Excalidraw, {
      ...props,
      excalidrawAPI: (handle: ExcalidrawHandle) => {
        setApi(handle);
        props.excalidrawAPI(handle);
      },
    } as never);
  };

  return {
    mount: host => {
      const root = createRoot(host);

      return {
        render: props => root.render(createElement(Canvas, props)),
        unmount: () => root.unmount(),
      };
    },
    // SAFETY: Excalidraw's restore takes any stored element JSON and returns full elements, each with an id and a version.
    restoreElements: elements => module.restoreElements(elements as never, null) as never,
    exportSvg: async elements => {
      // SAFETY: BoardElement is the element JSON Excalidraw itself produced.
      const svg = await module.exportToSvg({ elements: elements as never, appState: { exportBackground: false }, files: null });

      return svg.outerHTML;
    },
  };
};

let loadCanvas: () => Promise<BoardCanvasApi> = bundledCanvas;

export const useBoardCanvas = (loader: () => Promise<BoardCanvasApi>) => {
  loadCanvas = loader;
};

export const resetBoardCanvas = () => {
  loadCanvas = bundledCanvas;
};

export type BoardView = {
  scrollX: number;
  scrollY: number;
  zoom: number;
  live: ReadonlyMap<string, BoardElement>;
};

export const EMPTY_VIEW: BoardView = { scrollX: 0, scrollY: 0, zoom: 1, live: new Map() };

export type SurfaceMount = {
  sync(fade?: boolean): void;
  focus(): void;
  escape(): EscapeOutcome;
  settle(): Promise<void>;
  selected(): BoardElement[];
  inView(): BoardElement[];
  exportSvg(elements: readonly BoardElement[]): Promise<string>;
  highlight(marks: readonly { actor: string; name: string; colour: string; ids: readonly string[] }[]): void;
  dispose(): void;
};

export type SurfaceOptions = {
  host: HTMLElement;
  user: string;
  agentIds(): readonly string[];
  items(): readonly BoardItem[];
  onElements(changed: readonly BoardElement[]): void;
  onGesture(active: boolean): void;
  onSelect(ids: readonly string[]): void;
  onView(view: BoardView): void;
  onError(): void;
  onReady(): void;
  library: BoardLibrary;
};

const FADE_MS = 300;

const UI_OPTIONS = {
  canvasActions: {
    loadScene: false,
    saveToActiveFile: false,
    export: false,
    toggleTheme: false,
    saveAsImage: true,
  },
  tools: { image: false },
};

const drawing = (state: CanvasGesture | undefined): boolean =>
  state !== undefined && (
    Boolean(state.newElement)
    || Boolean(state.multiElement)
    || Boolean(state.editingTextElement)
    || Boolean(state.resizingElement)
    || Boolean(state.selectedElementsAreBeingDragged)
    || Boolean(state.isResizing)
    || Boolean(state.isRotating)
  );

export const mountBoardSurface = (options: SurfaceOptions): SurfaceMount => {
  let disposed = false;
  let root: MountedRoot | undefined;
  let stopAppearance: (() => void) | undefined;
  let stopPlace: (() => void) | undefined;
  let apiHandle: ExcalidrawHandle | undefined;
  let canvasApi: BoardCanvasApi | undefined;
  let pointerDown = false;
  let gesture = false;
  let stale = false;
  let fading = false;
  let current: readonly BoardElement[] = [];
  let synced = new Map<string, string>();
  let selection: readonly string[] = [];
  let viewed = "";
  let scroll = { x: 0, y: 0, zoom: 1 };

  const publish = () => {
    const live = current.filter(element => !element.isDeleted);

    const stamp = `${scroll.x}:${scroll.y}:${scroll.zoom}|${live.map(element => `${element.id}:${versionOf(element)}`).join()}`;

    if (stamp === viewed) return;

    viewed = stamp;
    options.onView({ scrollX: scroll.x, scrollY: scroll.y, zoom: scroll.zoom, live: new Map(live.map(element => [element.id, element])) });
  };

  const busy = () => pointerDown || gesture;

  const unsent = () => current.filter(element => synced.get(element.id) !== versionOf(element));

  const toElements = (api: BoardCanvasApi): BoardElement[] => {
    const colours = actorColours(options.host.ownerDocument.documentElement, options.agentIds());

    return api.restoreElements(options.items().map(item => itemToElement(item, colours.get(item.owner?.id ?? options.user) ?? "#fc6a3e")));
  };

  const show = (elements: BoardElement[]) => {
    current = elements;
    synced = new Map(elements.map(element => [element.id, versionOf(element)]));
    stale = false;
  };

  const fadeScene = (handle: ExcalidrawHandle, gone: readonly BoardElement[], next: readonly BoardElement[], added: ReadonlySet<string>) => {
    const started = performance.now();

    const dim = (element: BoardElement, by: number): BoardElement => ({ ...element, opacity: (Number(element.opacity) || 100) * by, version: element.version + 1, versionNonce: (element.versionNonce ?? 0) + 1 });

    const frame = (now: number) => {
      if (disposed) return;

      const progress = Math.min(1, (now - started) / FADE_MS);

      if (progress >= 1) {
        fading = false;
        handle.updateScene({ elements: next, captureUpdate: "NEVER" });

        return;
      }

      handle.updateScene({ elements: [...next.map(element => added.has(element.id) ? dim(element, progress) : element), ...gone.map(element => dim(element, 1 - progress))], captureUpdate: "NEVER" });
      requestAnimationFrame(frame);
    };

    fading = true;
    requestAnimationFrame(frame);
  };

  const pushScene = (fade = false) => {
    if (!apiHandle || !canvasApi || busy() || fading || unsent().length > 0) {
      stale = true;

      return;
    }

    const next = toElements(canvasApi);
    const keep = new Set(next.map(element => element.id));
    const had = new Set(current.map(element => element.id));
    const gone = current.filter(element => !element.isDeleted && !keep.has(element.id));
    const added = new Set(next.filter(element => !had.has(element.id)).map(element => element.id));

    show(next);
    publish();

    if (fade && (gone.length > 0 || added.size > 0) && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
      fadeScene(apiHandle, gone, next, added);

      return;
    }

    apiHandle.updateScene({ elements: next, captureUpdate: "NEVER" });
  };

  const flush = () => {
    const changed = unsent();

    for (const element of changed) synced.set(element.id, versionOf(element));

    if (changed.length > 0) options.onElements(changed);

    if (stale) pushScene();
  };

  const renderCanvas = (initial: BoardElement[]) => {
    if (!root || disposed) return;

    root.render({
      initialData: { elements: initial, scrollToContent: false },
      theme: appDark() ? "dark" : "light",
      UIOptions: UI_OPTIONS,
      library: options.library,
      excalidrawAPI: handle => {
        apiHandle = handle;

        if (!disposed) stopPlace ??= followPlace(options.host, () => apiHandle?.refresh());

        pushScene();

        announce();
      },
      onPointerUpdate: payload => {
        const active = payload.button === "down";

        if (active === pointerDown) return;

        pointerDown = active;
        options.onGesture(active);

        if (!busy()) flush();
      },
      onChange: (elements, appState) => {
        if (!fading) current = elements;

        gesture = drawing(appState);
        scroll = { x: appState?.scrollX ?? 0, y: appState?.scrollY ?? 0, zoom: appState?.zoom?.value ?? 1 };

        if (!fading) publish();

        const ids = Object.entries(appState?.selectedElementIds ?? {}).filter(([, on]) => on).map(([id]) => id);

        if (ids.join() !== selection.join()) {
          selection = ids;
          options.onSelect(ids);
        }

        if (!busy() && !fading) flush();
      },
    });
  };

  void loadCanvas()
    .then(api => {
      if (disposed) return;

      canvasApi = api;
      root = api.mount(options.host);

      const initial = toElements(api);

      show(initial);
      publish();
      renderCanvas(initial);
      stopAppearance = followAppAppearance(() => {
        if (!disposed) renderCanvas(initial);
      });
    })
    .catch(() => {
      if (!disposed) options.onError();
    });

  const announce = once(options.onReady);

  return {
    sync: fade => pushScene(fade),
    ...canvasControls(options.host, () => apiHandle, flush),
    selected: () => current.filter(element => !element.isDeleted && selection.includes(element.id)),
    inView: () => current.filter(element => !element.isDeleted),
    exportSvg: elements => canvasApi ? canvasApi.exportSvg(elements) : Promise.resolve(""),
    highlight: marks => {
      apiHandle?.updateScene({
        captureUpdate: "NEVER",
        collaborators: new Map(marks.map(mark => [mark.actor, {
          username: mark.name,
          selectedElementIds: Object.fromEntries(mark.ids.map(id => [id, true])),
          color: { background: mark.colour, stroke: mark.colour },
        }])),
      });
    },
    dispose: () => {
      disposed = true;
      stopAppearance?.();
      stopPlace?.();
      root?.unmount();
    },
  };
};
