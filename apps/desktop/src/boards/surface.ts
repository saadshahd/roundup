import type { BoardItem } from "@contracts/board/BoardItem";
import { appDark, followAppAppearance } from "../settings/preferences";
import { actorColours, itemToElement, versionOf } from "./excalidraw";
import type { BoardElement, ShownElement } from "./excalidraw";

type ExcalidrawHandle = {
  updateScene(scene: { elements?: readonly BoardElement[] }): void;
};

export type CanvasGesture = {
  newElement?: unknown;
  multiElement?: unknown;
  editingTextElement?: unknown;
  resizingElement?: unknown;
  selectedElementsAreBeingDragged?: boolean;
  isResizing?: boolean;
  isRotating?: boolean;
};

export type LibraryAdapter = {
  load(): Promise<{ libraryItems: readonly unknown[] } | null>;
  save(data: { libraryItems: readonly unknown[] }): Promise<void>;
};

export type BoardCanvasProps = {
  libraryAdapter: LibraryAdapter;
  initialData: { elements: BoardElement[]; scrollToContent: boolean };
  theme: "light" | "dark";
  UIOptions: { canvasActions: Record<string, boolean>; tools: { image: boolean } };
  onChange(elements: readonly BoardElement[], appState?: CanvasGesture): void;
  onPointerUpdate?(payload: { button: "down" | "up" }): void;
  excalidrawAPI(api: ExcalidrawHandle): void;
};

type ExcalidrawInput = Omit<BoardCanvasProps, "libraryAdapter"> | { excalidrawAPI: unknown; adapter: LibraryAdapter };

type MountedRoot = {
  render(props: BoardCanvasProps): void;
  unmount(): void;
};

type BoardCanvasApi = {
  mount(host: HTMLElement): MountedRoot;
  restoreElements(elements: readonly ShownElement[]): BoardElement[];
};

const bundledCanvas = async (): Promise<BoardCanvasApi> => {
  const [{ createElement, useState }, { createRoot }, module] = await Promise.all([
    import("react"),
    import("react-dom/client"),
    import("@excalidraw/excalidraw"),
    import("@excalidraw/excalidraw/index.css"),
  ]);

  // SAFETY: BoardCanvasProps and the library adapter are subsets of Excalidraw's props and of its useHandleLibrary options.
  const asExcalidraw = (value: ExcalidrawInput): never => value as never;

  const Board = ({ libraryAdapter, ...props }: BoardCanvasProps) => {
    const [api, setApi] = useState<unknown>(null);

    module.useHandleLibrary(asExcalidraw({ excalidrawAPI: api, adapter: libraryAdapter }));

    return createElement(module.Excalidraw, asExcalidraw({
      ...props,
      excalidrawAPI: (handle: ExcalidrawHandle) => {
        setApi(handle);
        props.excalidrawAPI(handle);
      },
    }));
  };

  return {
    mount: host => {
      const root = createRoot(host);

      return {
        render: props => root.render(createElement(Board, props)),
        unmount: () => root.unmount(),
      };
    },
    // SAFETY: Excalidraw's restore takes any stored element JSON and returns full elements, each with an id and a version.
    restoreElements: elements => module.restoreElements(elements as never, null) as never,
  };
};

let loadCanvas: () => Promise<BoardCanvasApi> = bundledCanvas;

export const useBoardCanvas = (loader: () => Promise<BoardCanvasApi>) => {
  loadCanvas = loader;
};

export const resetBoardCanvas = () => {
  loadCanvas = bundledCanvas;
};

export type SurfaceMount = {
  sync(): void;
  dispose(): void;
};

export type SurfaceOptions = {
  host: HTMLElement;
  user: string;
  agentIds(): readonly string[];
  items(): readonly BoardItem[];
  library: LibraryAdapter;
  onElements(changed: readonly BoardElement[]): void;
  onGesture(active: boolean): void;
  onError(): void;
};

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
  let apiHandle: ExcalidrawHandle | undefined;
  let canvasApi: BoardCanvasApi | undefined;
  let pointerDown = false;
  let gesture = false;
  let stale = false;
  let current: readonly BoardElement[] = [];
  let synced = new Map<string, string>();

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

  const pushScene = () => {
    if (!apiHandle || !canvasApi || busy() || unsent().length > 0) {
      stale = true;

      return;
    }

    const next = toElements(canvasApi);

    show(next);
    apiHandle.updateScene({ elements: next });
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
      libraryAdapter: options.library,
      initialData: { elements: initial, scrollToContent: false },
      theme: appDark() ? "dark" : "light",
      UIOptions: UI_OPTIONS,
      excalidrawAPI: handle => {
        apiHandle = handle;
        pushScene();
      },
      onPointerUpdate: payload => {
        const active = payload.button === "down";

        if (active === pointerDown) return;

        pointerDown = active;
        options.onGesture(active);

        if (!busy()) flush();
      },
      onChange: (elements, appState) => {
        current = elements;
        gesture = drawing(appState);

        if (!busy()) flush();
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
      renderCanvas(initial);
      stopAppearance = followAppAppearance(() => {
        if (!disposed) renderCanvas(initial);
      });
    })
    .catch(() => {
      if (!disposed) options.onError();
    });

  return {
    sync: pushScene,
    dispose: () => {
      disposed = true;
      stopAppearance?.();
      root?.unmount();
    },
  };
};
