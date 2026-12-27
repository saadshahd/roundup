import type { Terminal } from "@xterm/xterm";
import type { createCropFit, Size } from "./cropFit";

export const differs = (a: Size, b: Size): boolean => a.cols !== b.cols || a.rows !== b.rows;

const TYPE = ["fontFamily", "fontSize", "fontWeight", "lineHeight", "letterSpacing"] as const;

const measured = new WeakMap<HTMLElement, { by: string; size: Size }>();

export const createViewSize = (terminal: Terminal, element: HTMLElement, fitter: ReturnType<typeof createCropFit>, measurable: () => boolean, resized: (size: Size) => void) => {
  let asked: Size = { cols: 0, rows: 0 };

  const by = () => [fitter.crop(), ...TYPE.map(key => terminal.options[key])].join("|");

  const measure = (): Size | undefined => {
    const host = element.parentElement;
    const proposed = measurable() && !element.closest("[hidden]") ? fitter.propose() : undefined;

    if (proposed && host) measured.set(host, { by: by(), size: proposed });

    return proposed;
  };

  const ask = (proposed = measure()): Size => {
    const size = proposed ?? { cols: terminal.cols, rows: terminal.rows };

    if (differs(size, asked)) {
      asked = size;
      resized(size);
    }

    return size;
  };

  return {
    ask: () => ask(),
    known: (host: HTMLElement): Size => {
      const kept = measured.get(host);

      return ask(kept?.by === by() ? kept.size : undefined);
    },
    forget: () => { asked = { cols: 0, rows: 0 }; },
  };
};
