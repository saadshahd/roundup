import { makeEventListener } from "@solid-primitives/event-listener";
import { createRoot } from "solid-js";
import type { ILink, Terminal } from "@xterm/xterm";
import { trackHyperlinks } from "./hyperlinks";
import type { Core } from "./hyperlinks";
import { createLinkProvider, type PrintedLink } from "./linkProvider";
import type { Printed } from "./links";
import { rowAt } from "./rows";

export const LINK_CLICK_MS = 500;

export const LINK_REST_MS = 100;

export type LinkProbe = { kept(printed: Printed): boolean | undefined; ask(printed: Printed): Promise<boolean> };

const lineEnd = (terminal: Terminal, y: number) => {
  const line = rowAt(terminal.buffer.active, y - 1);

  if (!line) return terminal.cols;

  let end = terminal.cols;

  while (end > 0) {
    const cell = line.getCell(end - 1);
    const chars = cell?.getChars() ?? "";

    if (cell && (cell.getWidth() === 0 || (chars !== "" && chars !== " "))) break;
    end--;
  }

  return end;
};

const underline = (terminal: Terminal, host: HTMLElement, link: ILink): HTMLElement[] => {
  const screen = host.querySelector(".xterm-screen");
  const marks: HTMLElement[] = [];

  if (!screen) return marks;
  const buffer = terminal.buffer.active;

  for (let y = link.range.start.y; y <= link.range.end.y; y++) {
    const row = y - 1 - buffer.viewportY;

    if (row < 0 || row >= terminal.rows) continue;
    const x = y === link.range.start.y ? link.range.start.x - 1 : 0;
    const end = y === link.range.end.y ? link.range.end.x : lineEnd(terminal, y);
    const mark = host.ownerDocument.createElement("div");
    mark.className = "target-underline";
    mark.setAttribute("aria-hidden", "true");
    mark.style.left = `${100 * x / terminal.cols}%`;
    mark.style.top = `${100 * row / terminal.rows}%`;
    mark.style.width = `${100 * (end - x) / terminal.cols}%`;
    mark.style.height = `${100 / terminal.rows}%`;
    screen.append(mark);
    marks.push(mark);
  }

  return marks;
};

export const attachLinkGestures = (plain: Terminal, host: HTMLElement, open: (printed: Printed) => void, probe: () => LinkProbe | null = () => null) => {
  // SAFETY: pinned xterm 6.1 keeps per-cell OSC 8 state on `_core`; it registers its own OSC 8 link provider while constructing, which this module replaces.
  const terminal = plain as Terminal & { _core: Core };

  terminal._core._linkProviderService.linkProviders.length = 0;

  const known = (printed: Printed) => {
    const current = probe();

    return printed.kind !== "path" || !current || current.kept(printed) === true;
  };

  const shows = createLinkProvider(terminal, open, known);
  const presses = createLinkProvider(terminal, open, printed => printed.kind !== "path" || probe()?.kept(printed) !== false);
  let pointer: { clientX: number; clientY: number } | null = null;
  let pressed: { x: number; y: number; cell: number; row: number; link: ILink; reporting: boolean; dragged: boolean } | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending: (() => void) | null = null;
  let marks: HTMLElement[] = [];
  let shown = "";
  let rest: ReturnType<typeof setTimeout> | undefined;
  let restRow = 0;

  const cellAt = (event: { clientX: number; clientY: number }) => {
    const screen = host.querySelector(".xterm-screen");

    if (!screen) return null;
    const box = screen.getBoundingClientRect();
    const x = Math.floor((event.clientX - box.left) * terminal.cols / box.width);
    const row = Math.floor((event.clientY - box.top) * terminal.rows / box.height);

    if (x < 0 || x >= terminal.cols || row < 0 || row >= terminal.rows) return null;

    return { x, row: row + terminal.buffer.active.viewportY };
  };

  const hyperlinks = trackHyperlinks(terminal, open);

  const linkAt = (cell: { x: number; row: number } | null, provider = presses): ILink | undefined => {
    if (!cell) return undefined;
    const hyperlink = hyperlinks.at(cell);

    if (hyperlink !== undefined) return hyperlink ?? undefined;
    let found: ILink | undefined;
    provider.provideLinks(cell.row + 1, links => {
      found = links?.find(link => {
        const { start, end } = link.range;

        return (cell.row + 1 > start.y || cell.x + 1 >= start.x) && (cell.row + 1 < end.y || cell.x + 1 <= end.x);
      });
    });

    return found;
  };

  const refresh = () => {
    if (!pointer && shown === "") return;

    const link = linkAt(pointer && cellAt(pointer), shows);
    const { start, end } = link?.range ?? { start: { x: 0, y: 0 }, end: { x: 0, y: 0 } };
    const key = link ? [start.x, start.y, end.x, end.y, link.text, terminal.buffer.active.type, terminal.buffer.active.viewportY, terminal.cols, terminal.rows].join("|") : "";

    if (shown === key) return;
    shown = key;

    for (const mark of marks) mark.remove();
    marks = [];
    (terminal.element ?? host).style.cursor = link ? "pointer" : "";

    if (link) marks = underline(terminal, host, link);
  };

  const check = () => {
    const link: (ILink & Partial<PrintedLink>) | undefined = linkAt(pointer && cellAt(pointer));
    const printed = link?.printed;
    const current = probe();

    if (!printed || printed.kind !== "path" || !current || current.kept(printed) !== undefined) return;

    void current.ask(printed).then(refresh, refresh);
  };

  const cancel = () => { clearTimeout(timer); timer = undefined; pending = null; };

  const finish = () => {
    const activate = pending;
    cancel();
    activate?.();
  };

  const nextPress = (event: MouseEvent) => {
    if (event.detail > 1) cancel();
    else finish();
  };

  const down = (event: MouseEvent) => {
    cancel();
    const cell = cellAt(event);
    const link = linkAt(cell);

    if (event.button !== 0 || event.ctrlKey || event.altKey || !cell || !link) return;
    const reporting = terminal.modes.mouseTrackingMode !== "none";
    pressed = { x: event.clientX, y: event.clientY, cell: cell.x, row: cell.row, link, reporting, dragged: false };

    if (reporting) {
      event.stopPropagation();
      event.preventDefault();
      terminal.focus();

      if (event.detail > 1) {
        const line = rowAt(terminal.buffer.active, cell.row)?.translateToString() ?? "";
        const word = [...line.matchAll(/\S+/g)].find(match => match.index <= cell.x && match.index + match[0].length > cell.x);

        if (word) terminal.select(word.index, cell.row, word[0].length);
      }
    }
  };

  const move = (event: MouseEvent) => {
    pointer = { clientX: event.clientX, clientY: event.clientY };

    if (pressed && event.buttons) {
      pressed.dragged ||= Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) > 3;
      const cell = cellAt(event);

      if (pressed.reporting && cell && pressed.dragged) {
        event.stopPropagation();
        const first = pressed.row * terminal.cols + pressed.cell;
        const last = cell.row * terminal.cols + cell.x;
        const start = Math.min(first, last);
        terminal.select(start % terminal.cols, Math.floor(start / terminal.cols), Math.abs(last - first) + 1);
      }
    }

    restRow = terminal.buffer.active.viewportY;
    refresh();
    check();
  };

  const up = (event: MouseEvent) => {
    const gesture = pressed;
    pressed = null;

    if (!gesture) return;

    if (gesture.reporting) event.stopPropagation();

    if (event.detail !== 1 || gesture.dragged || terminal.hasSelection()) return;
    const link = linkAt(cellAt(event));

    if (!link || link.text !== gesture.link.text) return;

    if (/roundup:\/\//i.test(link.text)) return link.activate(event, link.text);

    pending = () => link.activate(event, link.text);
    timer = setTimeout(finish, LINK_CLICK_MS);
  };

  const leave = () => { pointer = null; clearTimeout(rest); rest = undefined; refresh(); };

  const lose = () => { pointer = null; pressed = null; cancel(); clearTimeout(rest); rest = undefined; refresh(); };

  const stopListeners = createRoot(dispose => {
    makeEventListener(host, "mousedown", down, true);
    makeEventListener(host, "mousemove", move, true);
    makeEventListener(host, "mouseleave", leave);
    const document = host.ownerDocument;
    makeEventListener(document, "mouseup", up, true);
    makeEventListener(document, "mousedown", nextPress, true);
    makeEventListener(document, "visibilitychange", lose);
    const view = document.defaultView;

    if (view) makeEventListener(view, "blur", lose);

    return dispose;
  });

  const rendered = terminal.onRender(() => {
    if ((!pointer && shown === "") || rest !== undefined) return;

    rest = setTimeout(() => {
      rest = undefined;
      refresh();

      if (terminal.buffer.active.viewportY === restRow) check();
    }, LINK_REST_MS);
  });

  return () => {
    cancel();
    clearTimeout(rest);
    rendered.dispose();

    for (const mark of marks) mark.remove();
    (terminal.element ?? host).style.cursor = "";
    stopListeners();
  };
};
