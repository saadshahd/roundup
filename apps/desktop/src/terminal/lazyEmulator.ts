import { untrack } from "solid-js";
import { captureFocus } from "../keys/focus";
import { appSettings } from "../settings/preferences";
import { copy as appCopy } from "./copy";
import type { Emulator, EmulatorFactory, Size } from "./emulator";

type Loader = () => Promise<EmulatorFactory>;

export const SHOWN_FRAME = "[data-terminal-frame]";

export const lazyEmulators = (load: Loader, view = false): EmulatorFactory => {
  let factory: Promise<EmulatorFactory> | undefined;
  let loaded: EmulatorFactory | undefined;
  const hosts = new WeakMap<HTMLElement, symbol>();

  return (id, copy) => {
    const created = (factory ??= load().then((create) => loaded = create));
    let real: Emulator | null = null;
    let disposed = false;
    let shownHost: HTMLElement | null = null;
    let showing: symbol | null = null;
    let size: Size = { cols: 80, rows: 24 };
    const queue: ((emulator: Emulator) => void)[] = [];

    const run = (call: (emulator: Emulator) => void) => {
      if (real) call(real);
      else queue.push(call);
    };

    const start = (create: EmulatorFactory): Emulator => {
      const emulator = real ??= create(id, copy);

      for (const call of queue.splice(0)) call(emulator);

      return emulator;
    };

    const ready = created.then((create) => disposed ? undefined : start(create).ready);

    return {
      prepare: (host, settled, signal) => {
        const waiting = new Promise<Size>((resolve, reject) => run(emulator => {
          if (!emulator.prepare) {
            reject(new Error(appCopy.terminalPreparationUnavailable));

            return;
          }

          void emulator.prepare(host, settled, signal).then(resolve, reject);
        }));

        if (!signal) return waiting;
        const cancelled = Promise.withResolvers<never>();
        const abort = () => cancelled.reject(signal.reason);
        signal.addEventListener("abort", abort, { once: true });

        if (signal.aborted) abort();

        return Promise.race([waiting, cancelled.promise]).finally(() => signal.removeEventListener("abort", abort));
      },
      bind: next => run(emulator => emulator.bind?.(next)),
      ready,
      write: (bytes, parsed) => run(emulator => emulator.write(bytes, parsed)),
      setSize: (next) => { size = next; run(emulator => emulator.setSize(next)); },
      setFontSize: (next) => run(emulator => emulator.setFontSize(next)),
      reset: () => run(emulator => emulator.reset()),
      setPictures: (pictures) => run(emulator => emulator.setPictures?.(pictures)),
      onInput: (listener) => run(emulator => emulator.onInput(listener)),
      onLink: (listener, probe) => run(emulator => emulator.onLink(listener, probe)),
      serialize: () => real?.serialize?.() ?? { ...size, data: "" },
      selection: () => real?.selection() ?? "",
      copyText: () => real?.copyText?.() ?? null,
      view: view ? { connect: calls => run(emulator => emulator.view?.connect(calls)), place: () => real?.view?.place() ?? null } : undefined,
      turns: () => real?.turns() ?? [],
      selectTurn: (index, extend) => run(emulator => emulator.selectTurn(index, extend)),
      playLines: printed => real?.playLines?.(printed) ?? [],
      onFrame: listener => run(emulator => emulator.onFrame?.(listener)),
      paste: (text) => run(emulator => emulator.paste(text)),
      show: (host, focus, crop) => {
        shownHost = host;

        const request = Symbol();
        hosts.set(host, request);
        showing = request;

        const shown = real ?? (view && loaded && !disposed ? start(loaded) : null);

        if (shown) return shown.show(host, focus, crop);
        const permission = captureFocus();
        run(emulator => {
          if (showing !== request || hosts.get(host) !== request) return;

          if (focus === false || !permission(() => emulator.show(host, focus, crop))) emulator.show(host, false, crop);
        });

        return size;
      },
      focus: () => {
        const permission = captureFocus();
        run(emulator => {
          if (shownHost && (!showing || hosts.get(shownHost) === showing)) permission(() => emulator.focus());
        });
      },
      park: () => run(emulator => emulator.park?.()),
      get compact() { return real?.compact; },
      blur: () => run(emulator => emulator.blur?.()),
      isFocused: () => real?.isFocused?.() ?? false,
      onFocusChange: (listener) => run(emulator => emulator.onFocusChange?.(listener)),
      fit: () => real?.fit() ?? size,
      isFitted: () => real ? (real.isFitted?.() ?? true) : false,
      setRestoring: (restoring) => run(emulator => emulator.setRestoring?.(restoring)),
      redraw: () => run(emulator => emulator.redraw?.()),
      onResize: (listener) => run(emulator => emulator.onResize?.(listener)),
      isAtBottom: () => real?.isAtBottom() ?? true,
      scrollPlace: () => real?.scrollPlace?.() ?? null,
      scrollRange: () => real?.scrollRange?.() ?? { visibleRows: 0, totalRows: 0 },
      restoreScroll: (place) => run(emulator => emulator.restoreScroll?.(place)),
      onScroll: (listener) => run(emulator => emulator.onScroll(listener)),
      onRows: (listener) => run(emulator => emulator.onRows?.(listener)),
      scrollToBottom: () => run(emulator => emulator.scrollToBottom()),
      dispose: () => {
        disposed = true;
        real?.dispose();

        if (view) real = null;
      },
    };
  };
};

declare global {
  interface Window {
    __ROUNDUP_GPU_TERMINAL__?: boolean;
    __ROUNDUP_ONE_ENGINE__?: boolean;
  }
}

const isStored = (key: string): boolean => {
  try {
    return typeof localStorage !== "undefined" && localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
};

const clearStored = (key: string): void => {
  try {
    if (typeof localStorage !== "undefined") localStorage.removeItem(key);
  } catch {
    return;
  }
};

export const isGpuTerminalEnabled = (): boolean =>
  (typeof window !== "undefined" && window.__ROUNDUP_GPU_TERMINAL__ === true)
  || import.meta.env.VITE_ROUNDUP_GPU_TERMINAL === "1"
  || untrack(appSettings).gpuTerminal
  || isStored("roundup.gpuTerminal");

export const prepareGpuTerminal = async (): Promise<void> => {
  if (!isGpuTerminalEnabled() && import.meta.env.VITE_ROUNDUP_PERF_GPU !== "1") return;

  const [{ callNativeNow }] = await Promise.all([import("./nativeProtocol"), import("./nativeEmulator")]);

  await callNativeNow("gpu_terminal_prepare", {});
};

export const isOneEngineEnabled = (): boolean =>
  (typeof window !== "undefined" && window.__ROUNDUP_ONE_ENGINE__ === true)
  || import.meta.env.VITE_ROUNDUP_ONE_ENGINE === "1"
  || untrack(appSettings).oneEngine
  || isStored("roundup.oneEngine");

export const clearLegacyGpuTerminalFlag = (): void => clearStored("roundup.gpuTerminal");

export const clearOneEngineFlag = (): void => clearStored("roundup.oneEngine");

export const lazyXtermEmulators = (scope?: string): EmulatorFactory => {
  if (isOneEngineEnabled()) return lazyEmulators(() => import("./viewPainters").then(module => module.createViewEmulators()), true);

  return lazyEmulators(() => isGpuTerminalEnabled()
    ? import("./nativeEmulator").then(module => module.createNativeGpuEmulators(undefined, scope))
    : import("./emulator").then(module => module.createXtermEmulators()));
};
