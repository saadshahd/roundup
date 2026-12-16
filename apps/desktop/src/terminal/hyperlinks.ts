import type { ILink, Terminal } from "@xterm/xterm";
import type { Printed } from "./links";

type Span = { type: string; uri: string; start: { x: number; y: number }; end: { x: number; y: number } | null };

const MAX_SPANS = 200;

export const trackHyperlinks = (terminal: Terminal, open: (printed: Printed) => void) => {
  const spans: Span[] = [];

  const cursor = () => ({ x: terminal.buffer.active.cursorX + 1, y: terminal.buffer.active.baseY + terminal.buffer.active.cursorY + 1 });

  const osc = terminal.parser.registerOscHandler(8, data => {
    const uri = data.slice(data.indexOf(";") + 1);
    const current = spans.at(-1);

    if (current && current.end === null) current.end = cursor();

    if (uri !== "") spans.push({ type: terminal.buffer.active.type, uri, start: cursor(), end: null });

    if (spans.length > MAX_SPANS) spans.shift();

    return false;
  });

  const at = (cell: { x: number; row: number }): ILink | undefined => {
    const index = cell.row * terminal.cols + cell.x;

    for (const { type, uri, start, end } of spans) {
      const to = end ?? cursor();
      const from = (start.y - 1) * terminal.cols + start.x - 1;
      const last = (to.y - 1) * terminal.cols + to.x - 1;

      if (type !== terminal.buffer.active.type || index < from || index >= last) continue;

      return {
        range: { start, end: { x: to.x > 1 ? to.x - 1 : terminal.cols, y: to.x > 1 ? to.y : to.y - 1 } },
        text: uri,
        activate: event => { if (event.button === 0) open({ kind: "url", url: uri }); },
      };
    }

    return undefined;
  };

  return { at, dispose: () => osc.dispose() };
};
