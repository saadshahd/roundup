import { captureFocus } from "../keys/focus";
import type { ActivationSource } from "../keys/registry";
import { createSignal, type Accessor } from "solid-js";
import type { JSX } from "@solidjs/web";

export type DrawerContent = () => JSX.Element;

export type DrawerState = {
  content: Accessor<DrawerContent | null>;
  open(content: DrawerContent, source?: ActivationSource, surface?: { kind: string; project: string }): void;
  surface: Accessor<{ kind: string; project: string } | null>;
  close(source?: ActivationSource): void;
  size: Accessor<{ maximised: boolean; toggle: (source: ActivationSource) => void } | null>;
  bindSize(size: () => { maximised: boolean; toggle: (source: ActivationSource) => void }): () => void;
  source: Accessor<ActivationSource>;
};

export const fillsCentre = (kind: string | undefined) => kind === "todo" || kind === "pad" || kind === "removed-agent";

export const DRAWER_EASING = "var(--easing-out)";

export const createDrawer = (): DrawerState => {
  const [content, setContent] = createSignal<DrawerContent | null>(null);

  const [surface, setSurface] = createSignal<{ kind: string; project: string } | null>(null);
  const [source, setSource] = createSignal<ActivationSource>("pointer");

  const [size, setSize] = createSignal<(() => { maximised: boolean; toggle: (source: ActivationSource) => void }) | null>(null);

  return {
    content,
    source,
    size: () => size()?.() ?? null,
    bindSize: (next) => {
      setSize(() => next);

      return () => setSize(null);
    },
    surface,
    open: (next, from = "pointer", side) => { captureFocus(true); setSurface(side ?? null); setSource(from); setContent(() => next); },
    close: (from = "pointer") => { setSource(from); setContent(null); },
  };
};
