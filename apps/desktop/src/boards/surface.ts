import type { BoardItem } from "@contracts/board/BoardItem";
import { appDark, followAppAppearance } from "../settings/preferences";
import { actorColours, itemToSkeleton } from "./excalidraw";
import type { BoardElement, ElementSkeleton } from "./excalidraw";

type ExcalidrawHandle = {
  updateScene(scene: { elements?: readonly BoardElement[] }): void;
};

export type BoardCanvasProps = {
  initialData: { elements: BoardElement[]; scrollToContent: boolean };
  theme: "light" | "dark";
  UIOptions: { canvasActions: Record<string, boolean> };
  onChange(elements: readonly BoardElement[]): void;
  onPointerUpdate?(payload: { button: "down" | "up" }): void;
  excalidrawAPI(api: ExcalidrawHandle): void;
};

type MountedRoot = {
  render(props: BoardCanvasProps): void;
  unmount(): void;
};

type BoardCanvasApi = {
  mount(host: HTMLElement): MountedRoot;
  convertToExcalidrawElements(skeletons: ElementSkeleton[], options: { regenerateIds: false }): BoardElement[];
};

const bundledCanvas = async (): Promise<BoardCanvasApi> => {
  const [{ createElement }, { createRoot }, module] = await Promise.all([
    import("react"),
    import("react-dom/client"),
    import("@excalidraw/excalidraw"),
    import("@excalidraw/excalidraw/index.css"),
  ]);

  return {
    mount: host => {
      const root = createRoot(host);

      return {
        // SAFETY: BoardCanvasProps is a strict subset of Excalidraw's props and callback signatures.
        render: props => root.render(createElement(module.Excalidraw, props as never)),
        unmount: () => root.unmount(),
      };
    },
    // SAFETY: ElementSkeleton matches Excalidraw's skeleton input and returns BoardElement records with ids and versions.
    convertToExcalidrawElements: (skeletons, options) => module.convertToExcalidrawElements(skeletons as never, options) as never,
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
  sync(items: readonly BoardItem[]): void;
  dispose(): void;
};

export type SurfaceOptions = {
  host: HTMLElement;
  user: string;
  agentIds(): readonly string[];
  onElements(elements: readonly BoardElement[]): void;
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
};

export const mountBoardSurface = (options: SurfaceOptions): SurfaceMount => {
  let disposed = false;
  let root: MountedRoot | undefined;
  let stopAppearance: (() => void) | undefined;
  let apiHandle: ExcalidrawHandle | undefined;
  let canvasApi: BoardCanvasApi | undefined;
  let latestItems: readonly BoardItem[] = [];
  let suppress = false;
  let pointerDown = false;
  let currentElements: readonly BoardElement[] = [];

  const toElements = (api: BoardCanvasApi, items: readonly BoardItem[]): BoardElement[] => {
    const colours = actorColours(options.host.ownerDocument.documentElement, options.agentIds());
    const skeletons = items.map(item => itemToSkeleton(item, options.user, colours.get(item.owner?.id ?? options.user) ?? "#fc6a3e"));

    return api.convertToExcalidrawElements(skeletons, { regenerateIds: false });
  };

  const pushScene = (items: readonly BoardItem[]) => {
    latestItems = items;

    if (!apiHandle || !canvasApi || pointerDown) return;

    const next = toElements(canvasApi, items);

    suppress = true;
    currentElements = next;
    apiHandle.updateScene({ elements: next });
    suppress = false;
  };

  const renderCanvas = (api: BoardCanvasApi) => {
    if (!root || disposed) return;

    const initial = toElements(api, latestItems);

    currentElements = initial;
    root.render({
      initialData: { elements: initial, scrollToContent: false },
      theme: appDark() ? "dark" : "light",
      UIOptions: UI_OPTIONS,
      excalidrawAPI: handle => {
        apiHandle = handle;

        if (latestItems.length > 0) pushScene(latestItems);
      },
      onPointerUpdate: payload => {
        const active = payload.button === "down";

        if (active === pointerDown) return;

        pointerDown = active;
        options.onGesture(active);

        if (!active && apiHandle) pushScene(latestItems);
      },
      onChange: elements => {
        if (suppress) return;

        currentElements = elements;
        options.onElements(elements);
      },
    });
  };

  void loadCanvas()
    .then(api => {
      if (disposed) return;

      canvasApi = api;
      root = api.mount(options.host);
      renderCanvas(api);
      stopAppearance = followAppAppearance(() => {
        if (canvasApi && !disposed) {
          suppress = true;
          renderCanvas(canvasApi);
          suppress = false;
        }
      });
    })
    .catch(() => {
      if (!disposed) options.onError();
    });

  return {
    sync: items => {
      pushScene(items);
    },
    dispose: () => {
      disposed = true;
      stopAppearance?.();
      root?.unmount();
      void currentElements;
    },
  };
};
