import type { IBufferNamespace, IEvent, IMarker, Terminal } from "@xterm/xterm";
import type { TextPlace } from "@contracts/terminal/TextPlace";
import type { Turn } from "@contracts/terminal/Turn";
import { logFailure } from "../app/log";
import { copy } from "./copy";
import { WRAP_ROWS } from "./rows";

export type ViewCalls = {
  scroll(line: number | null): Promise<void>;
  text(from: TextPlace, to: TextPlace): Promise<string>;
  turns(): Promise<Turn[]>;
};

export type ViewPlace = { cols: number; rows: number; first: number; top: number; end: number; alt: boolean; joined: boolean; turns: number };

type Spot = [number, number];

type Attributes = { fg: number; bg: number };

type Line = {
  isWrapped: boolean;
  translateToString(trimRight?: boolean): string;
  getTrimmedLength(): number;
  setCellFromCodepoint(at: number, code: number, width: number, attributes: Attributes): void;
  addCodepointToCell(at: number, code: number, width: number): void;
};

type Lines = { get(row: number): Line | undefined; readonly length: number };

type Buffer = { ydisp: number; ybase: number; x: number; y: number; lines: Lines; clear(): void; fillViewportRows(): void; getNullCell(): Attributes; getBlankLine(attributes: Attributes, isWrapped?: boolean): Line };

type BufferService = { readonly buffer: Buffer; resize(cols: number, rows: number): void };

type Model = { _bufferService: BufferService; selectionStart: Spot | undefined; selectionEnd: Spot | undefined; selectionStartLength: number; isSelectAllActive: boolean };

type Core = {
  _bufferService: BufferService;
  _inputHandler: { print(codes: Uint32Array, start: number, end: number): void; getAttrData(): Attributes };
  _viewport?: { _bufferService: BufferService; _latestYDisp: number | undefined; _scrollableElement: { getScrollPosition(): { scrollTop: number } }; _sync(): void; onRequestScrollLines(listener: (lines: number) => void): { dispose(): void } };
  _mouseService?: { _bufferService: BufferService };
  _selectionService?: { _bufferService: BufferService; _model: Model; _activeSelectionMode: number; _dragScrollAmount: number; _handleTrim: (amount: number) => void; refresh(): void };
  _renderService?: { handleSelectionChanged: (start: Spot | undefined, end: Spot | undefined, column: boolean) => void };
  coreService: { decPrivateModes: { synchronizedOutput: boolean } };
  unicodeService: { wcwidth(code: number): number };
};

const HEADER = 7502;

const CELL = 7504;

const NARROW = Uint32Array.of(0x20);

const WIDE = Uint32Array.of(0x3000);

const COLUMN_MODE = 3;

// SAFETY: every property not named here is read from `base` through the prototype, so the result has the whole of `T`.
const over = <T extends object>(base: T, properties: PropertyDescriptorMap): T => Object.create(base, properties) as T;

const parseHeader = (data: string): ViewPlace | null => {
  const [cols, rows, first, top, end, alt, joined, turns = 0] = data.split(";").map(Number);

  if (!cols || !rows || first === undefined || top === undefined || end === undefined || ![first, top, end].every(Number.isSafeInteger)) return null;

  return { cols, rows, first, top, end, alt: alt === 1, joined: joined === 1, turns };
};

const layOut = (text: string, cols: number, continues: boolean, buffer: Buffer, width: (code: number) => number): Line[] => {
  const attributes = buffer.getNullCell();
  const laid: Line[] = [];
  let x = cols;

  for (const char of text) {
    const code = char.codePointAt(0) ?? 0;
    const cells = width(code);

    if (cells === 0) {
      laid.at(-1)?.addCodepointToCell(x - 1, code, 0);
      continue;
    }

    if (x + cells > cols) {
      laid.push(buffer.getBlankLine(attributes, continues || laid.length > 0));
      x = 0;
    }

    const line = laid.at(-1);

    line?.setCellFromCodepoint(x, code, cells, attributes);

    if (cells === 2) line?.setCellFromCodepoint(x + 1, 0, 0, attributes);

    x += cells;
  }

  return laid;
};

const ownText = (line: Line, matches: (text: string) => boolean): string | undefined =>
  [line.translateToString(), line.translateToString(true)].find(matches);

const createListeners = () => {
  const listeners = new Set<() => void>();

  return {
    add: (listener: () => void) => {
      listeners.add(listener);

      return { dispose: () => { listeners.delete(listener); } };
    },
    fire: () => { for (const listener of listeners) listener(); },
  };
};

const createEdges = (terminal: Terminal, core: Core, place: () => ViewPlace, calls: () => ViewCalls | null) => {
  const edge = (lineOf: (at: ViewPlace) => number, read: (at: ViewPlace, line: Line, call: ViewCalls) => Promise<Line[]>) => {
    let key = "";
    let source: ViewCalls | null = null;
    let reading = false;
    let rows: Line[] = [];

    return (): Line[] => {
      const at = place();
      const line = core._bufferService.buffer.lines.get(lineOf(at) - at.top);
      const call = calls();

      if (!line || !call) return [];

      const wanted = [at.first, at.top, Math.min(at.end - at.top, at.rows + WRAP_ROWS), at.cols, at.rows, at.joined, line.translateToString()].join("|");

      if (wanted === key && call === source) return rows;

      rows = [];

      if (reading) return rows;

      key = wanted;
      source = call;
      reading = true;
      void read(at, line, call).then((read) => {
        if (key !== wanted || calls() !== call || read.length === 0) return;

        rows = read;
        terminal.refresh(0, terminal.rows - 1);
      }, (failure: Error) => logFailure(copy.rowsBeyondViewLog, failure)).finally(() => { reading = false; });

      return rows;
    };
  };

  const width = (code: number) => core.unicodeService.wcwidth(code);

  const above = edge((at) => at.top, async (at, line, call) => {
    if (!at.joined) return [];

    const text = await call.text({ line: Math.max(at.first, at.top - WRAP_ROWS), col: 0 }, { line: at.top, col: at.cols - 1 });
    const joined = text.split("\n").at(-1) ?? "";
    const own = ownText(line, (shown) => joined.endsWith(shown));

    return own === undefined ? [] : layOut(joined.slice(0, joined.length - own.length), at.cols, false, core._bufferService.buffer, width);
  });

  const below = edge((at) => at.top + at.rows - 1, async (at, line, call) => {
    if (line.getTrimmedLength() < at.cols - 1) return [];

    const text = await call.text({ line: at.top + at.rows - 1, col: 0 }, { line: Math.min(at.end - 1, at.top + at.rows - 1 + WRAP_ROWS), col: at.cols - 1 });
    const joined = text.split("\n")[0] ?? "";
    const shown = ownText(line, (kept) => joined.startsWith(kept));

    return shown === undefined ? [] : layOut(joined.slice(shown.length), at.cols, true, core._bufferService.buffer, width);
  });

  return (line: number): Line | undefined => {
    const at = place();

    if (line === at.top) {
      const shown = core._bufferService.buffer.lines.get(0);

      return shown && above().length > 0 ? over(shown, { isWrapped: { value: true } }) : shown;
    }

    if (line < at.first || line >= at.end) return undefined;

    if (line < at.top) return at.top - line > WRAP_ROWS ? undefined : above().at(line - at.top);

    return line - at.top - at.rows >= WRAP_ROWS ? undefined : below()[line - at.top - at.rows];
  };
};

const createScroller = (place: () => ViewPlace, calls: () => ViewCalls | null) => {
  let wanted: number | "end" | null = null;
  let sent: number | "end" | null = null;

  const bottom = () => Math.max(place().first, place().end - place().rows);
  const target = (line: number | "end") => line === "end" ? bottom() : Math.min(bottom(), Math.max(place().first, line));

  const send = (): void => {
    const call = calls();

    if (sent !== null || wanted === null || !call) return;

    const asked = wanted;

    sent = asked;
    void call.scroll(asked === "end" ? null : target(asked)).then(() => {}, () => { if (calls() === call && wanted === asked) wanted = null; }).then(() => {
      if (calls() !== call) return;

      sent = null;

      if (wanted !== asked) send();
    });
  };

  return {
    top: () => wanted === null ? place().top : target(wanted),
    ask: (line: number | "end"): void => {
      if (place().alt) return;

      const next = line === "end" || line >= bottom() ? "end" : target(line);

      if (next === wanted || (wanted === null && target(next) === place().top)) return;

      wanted = next;
      send();
    },
    arrived: () => { if (wanted !== null && (sent === null || target(wanted) === place().top)) wanted = null; },
    forget: () => { wanted = null; sent = null; },
  };
};

const createTurns = (place: () => ViewPlace, calls: () => ViewCalls | null, changed: () => void) => {
  let known: Turn[] = [];
  let heard = 0;
  let reading = false;

  const read = (): void => {
    const call = calls();
    const asked = place().turns;

    if (!call || reading || asked === heard) return;

    reading = true;
    heard = asked;
    void call.turns().then((turns) => {
      if (calls() !== call) return;

      known = turns;
      changed();
    }, (failure: Error) => logFailure(copy.turnsLog, failure)).finally(() => {
      reading = false;
      read();
    });
  };

  return {
    read,
    kept: (): readonly Turn[] => {
      const { alt, first } = place();
      const oldest = alt ? -1 : known.findIndex((turn) => turn.first >= first);

      return oldest < 0 ? [] : known.slice(oldest);
    },
    forget: (): void => { known = []; heard = 0; },
  };
};

const lastCell = (end: Spot, cols: number): TextPlace => end[0] === 0 ? { line: end[1] - 1, col: cols - 1 } : { line: end[1], col: end[0] - 1 };

export const createViewTerminal = (terminal: Terminal) => {
  // SAFETY: pinned xterm 6.1 keeps these services on `_core`; its public API has no way to give scrolling and selection lines the painter does not hold.
  const core = (terminal as Terminal & { _core: Core })._core;
  const blank = (): ViewPlace => ({ cols: terminal.cols, rows: terminal.rows, first: 0, top: 0, end: terminal.rows, alt: false, joined: false, turns: 0 });
  let place: ViewPlace | null = null;
  let calls: ViewCalls | null = null;
  let moved = false;
  const now = () => place ?? blank();
  const scrolled = createListeners();
  const repainted = createListeners();
  const scroller = createScroller(now, () => calls);
  const beyond = createEdges(terminal, core, now, () => calls);
  const turns = createTurns(now, () => calls, () => terminal.refresh(0, terminal.rows - 1));

  const lineAt = (line: number): Line | undefined => {
    const row = line - now().top;

    return row > 0 && row < terminal.rows ? core._bufferService.buffer.lines.get(row) : beyond(line);
  };

  const wrappedRange = (line: number) => {
    let first = line;
    let last = line;

    while (lineAt(first)?.isWrapped && lineAt(first - 1)) first--;

    while (lineAt(last + 1)?.isWrapped) last++;

    return { first, last };
  };

  const buffer = (): Buffer => over(core._bufferService.buffer, {
    ydisp: { get: () => core._selectionService?._dragScrollAmount ? scroller.top() : now().top },
    ybase: { get: () => Math.max(now().top, now().end - now().rows) },
    lines: { get: () => over(core._bufferService.buffer.lines, { get: { value: lineAt }, length: { get: () => now().end } }) },
    getWrappedRangeForLine: { value: wrappedRange },
    hasScrollback: { get: () => !now().alt },
  });

  const viewportBuffer = { get ydisp() { return scroller.top() - now().first; }, lines: { get length() { return now().end - now().first; } } };
  const inLines = over(core._bufferService, { buffer: { get: buffer } });

  const screen = over(terminal, {
    _core: { value: over(core, { _bufferService: { value: inLines } }) },
    buffer: { get: () => over(terminal.buffer, { active: { get: () => over(terminal.buffer.active, { _buffer: { get: buffer } }) } }) satisfies IBufferNamespace },
    registerMarker: { value: (offset: number): IMarker => terminal.registerMarker(offset + buffer().ybase - now().top) },
    scrollToLine: { value: (line: number) => scroller.ask(line) },
    scrollToBottom: { value: () => scroller.ask("end") },
    onScroll: { get: (): IEvent<number> => (listener) => scrolled.add(() => listener(now().top)) },
    onSelectionChange: { get: (): IEvent<void> => (listener) => {
      const changes = [terminal.onSelectionChange(listener), repainted.add(() => listener())];

      return { dispose: () => { for (const change of changes) change.dispose(); } };
    } },
  });

  const resize = ({ cols, rows }: ViewPlace): void => {
    if (cols === terminal.cols && rows === terminal.rows) return;

    const model = core._selectionService?._model;
    const kept = model && cols === terminal.cols ? { selectionStart: model.selectionStart, selectionEnd: model.selectionEnd, selectionStartLength: model.selectionStartLength, isSelectAllActive: model.isSelectAllActive } : null;

    terminal.clearSelection();
    core._bufferService.resize(cols, rows);
    core._bufferService.buffer.clear();
    core._bufferService.buffer.fillViewportRows();

    if (model && kept) Object.assign(model, kept);
  };

  const header = terminal.parser.registerOscHandler(HEADER, (data) => {
    const next = parseHeader(data);

    if (!next) return true;

    resize(next);

    if (place && place.alt !== next.alt) terminal.clearSelection();

    moved ||= !place || place.top !== next.top || place.end !== next.end || place.first !== next.first;
    place = next;
    scroller.arrived();
    turns.read();

    return true;
  });

  const cell = terminal.parser.registerOscHandler(CELL, (data) => {
    const width = data.startsWith("2;") ? 2 : 1;
    const text = data.slice(2);
    const [first = 0, ...joined] = [...text].map((char) => char.codePointAt(0) ?? 0);

    core._inputHandler.print(width === 2 ? WIDE : NARROW, 0, 1);

    const { x, y, lines } = core._bufferService.buffer;
    const line = lines.get(y);

    line?.setCellFromCodepoint(x - width, first, width, core._inputHandler.getAttrData());

    for (const code of joined) line?.addCodepointToCell(x - width, code, width);

    return true;
  });

  const parsed = terminal.onWriteParsed(() => {
    const end = core._selectionService && terminal.getSelectionPosition()?.end;

    if (end && end.y < now().first) terminal.clearSelection();
    else if (end) {
      core._selectionService?.refresh();
      repainted.fire();
    }

    if (!moved) return;

    moved = false;
    scrolled.fire();
  });

  const readSelection = async (): Promise<string> => {
    const start = core._selectionService?._model.isSelectAllActive ? { x: 0, y: now().first } : terminal.getSelectionPosition()?.start;
    const end = terminal.getSelectionPosition()?.end;
    const { first, top, rows, cols } = now();

    if (!start || !end || !calls) return terminal.getSelection();

    if ((start.y >= top && end.y < top + rows) || core._selectionService?._activeSelectionMode === COLUMN_MODE) return terminal.getSelection();

    const text = await calls.text(start.y < first ? { line: first, col: 0 } : { line: start.y, col: start.x }, lastCell([end.x, end.y], cols));

    return text.replaceAll("\u00a0", " ");
  };

  return {
    screen,
    opened: (): void => {
      const { _viewport: viewport, _mouseService: mouse, _selectionService: selection, _renderService: renderer } = core;

      if (!viewport || !mouse || !selection || !renderer) return;

      viewport._bufferService = over(core._bufferService, { buffer: { value: viewportBuffer } });
      viewport.onRequestScrollLines((lines) => scroller.ask(scroller.top() + lines));
      mouse._bufferService = inLines;
      selection._bufferService = inLines;
      selection._model._bufferService = inLines;
      selection._handleTrim = () => {};

      const paint = renderer.handleSelectionChanged.bind(renderer);
      const onScreen = (spot: Spot | undefined): Spot | undefined => spot && [spot[0], spot[1] - now().top];

      renderer.handleSelectionChanged = (start, end, column) => paint(onScreen(start), onScreen(end), column);
    },
    connect: (next: ViewCalls): void => {
      calls = next;
      turns.forget();
    },
    turns: turns.kept,
    place: () => place,
    atBottom: () => scroller.top() >= buffer().ybase,
    scrollPlace: () => scroller.top() >= buffer().ybase ? null : { line: scroller.top(), anchor: "" },
    sync: (): void => {
      const viewport = core._viewport;
      const height = terminal.dimensions?.css.cell.height;

      if (!viewport || !place || core.coreService.decPrivateModes.synchronizedOutput || !height) return;

      if (Math.round(viewport._scrollableElement.getScrollPosition().scrollTop / height) !== viewportBuffer.ydisp) viewport._latestYDisp = undefined;

      viewport._sync();
      viewport._latestYDisp = viewportBuffer.ydisp;
    },
    copyText: (): Promise<string> | null => terminal.hasSelection() ? readSelection() : null,
    forget: (): void => {
      place = null;
      calls = null;
      moved = false;
      scroller.forget();
      turns.forget();
    },
    dispose: (): void => { header.dispose(); cell.dispose(); parsed.dispose(); },
  };
};
