import type { IBufferCell, IDecoration, IMarker, Terminal } from "@xterm/xterm";
import { pictureUrl } from "../app/tauri";
import { DIACRITICS } from "./pictureDiacritics";
import { rowAt } from "./rows";

const PLACEHOLDER = String.fromCodePoint(0x10eeee);

type Known = { path: string; cols?: number; rows?: number };

type Slice = { key: string; element: string; line: number; x: number; width: number; height: number; path: string; spill?: number; part: { col: number; row: number; cols: number; rows: number } };

type Direct = { seq: number; id: string; place: string; marker: IMarker; x: number; width: number; from: number; to: number; rows: number; path: string };

type Run = { line: number; x: number; width: number; id: string; row: number; col: number };

type Core = { _core: { _bufferService: { buffer: { x: number } }; _inputHandler: { lineFeed(): boolean } } };

const hasCore = (terminal: Terminal): terminal is Terminal & Core => "_core" in terminal;

const advance = (terminal: Terminal, cols: number, rows: number) => {
  // SAFETY: pinned xterm 6.1 keeps the cursor on `_core._bufferService.buffer` and moves a line through `_core._inputHandler.lineFeed`.
  if (!hasCore(terminal)) return;

  const { _core: core } = terminal;

  for (let line = 1; line < rows; line += 1) core._inputHandler.lineFeed();

  core._bufferService.buffer.x = Math.min(core._bufferService.buffer.x + cols, terminal.cols - 1);
};

type Blobs = { acquire: (path: string, owner: string) => Promise<string | null>; release: (owner: string) => void; retain: (live: ReadonlySet<string>) => void };

const blobStore = (): Blobs => {
  const byPath = new Map<string, { url: Promise<string | null>; owners: Set<string> }>();
  const pathOf = new Map<string, string>();

  const fetchUrl = async (path: string) => {
    try {
      const response = await fetch(pictureUrl(path));

      return response.ok ? URL.createObjectURL(await response.blob()) : null;
    } catch {
      return null;
    }
  };

  const release = (owner: string) => {
    const path = pathOf.get(owner);
    const entry = path === undefined ? undefined : byPath.get(path);

    pathOf.delete(owner);
    entry?.owners.delete(owner);

    if (path === undefined || !entry || entry.owners.size > 0) return;

    byPath.delete(path);
    void entry.url.then((url) => { if (url) URL.revokeObjectURL(url); });
  };

  return {
    acquire: (path, owner) => {
      const entry = byPath.get(path) ?? { url: fetchUrl(path), owners: new Set<string>() };

      byPath.set(path, entry);
      entry.owners.add(owner);
      pathOf.set(owner, path);

      return entry.url;
    },
    release,
    retain: (live) => { for (const owner of pathOf.keys()) if (!live.has(owner)) release(owner); },
  };
};

const BUSY_FRAMES = 3;

const STREAM_MS = 100;

const sizeElement = (image: HTMLImageElement, slice: Slice) => {
  const { part } = slice;

  image.style.left = `${-part.col / slice.width * 100}%`;
  image.style.width = `${part.cols / slice.width * 100}%`;
  image.style.top = `${-part.row / slice.height * 100}%`;
  image.style.height = `${part.rows / slice.height * 100}%`;
};

const pictureElement = (slice: Slice, blobs: Blobs): HTMLImageElement => {
  const image = document.createElement("img");

  image.alt = "";
  image.draggable = false;
  image.decoding = "async";
  image.className = "terminal-picture";
  sizeElement(image, slice);
  image.style.visibility = "hidden";
  // listener-owner: the image lives only inside its decoration's element and goes with it.
  image.addEventListener("load", () => { image.style.visibility = ""; });
  // listener-owner: the image lives only inside its decoration's element and goes with it.
  image.addEventListener("error", () => image.remove());
  void blobs.acquire(slice.path, slice.element).then((url) => { if (url && image.parentElement) image.src = url; });

  return image;
};

const showInAlternate = (terminal: Terminal, element: HTMLElement, marker: IMarker, cells: { x: number; width: number; height: number }, cellSize: () => { width: number; height: number }) => {
  const buffer = terminal.buffer.active;
  const line = marker.line - buffer.viewportY;

  if (buffer.type !== "alternate" || marker.isDisposed || line < 0 || line >= terminal.rows) return;

  const { width: cellWidth, height: cellHeight } = cellSize();

  element.style.display = "block";
  element.style.left = `${cells.x * cellWidth}px`;
  element.style.top = `${line * cellHeight}px`;
  element.style.width = `${Math.round(cells.width * cellWidth)}px`;
  element.style.height = `${cells.height * cellHeight}px`;
};

const cellSizer = (terminal: Terminal) => {
  let measured: { width: number; height: number } | null = null;

  return () => {
    if (!measured) {
      const screen = terminal.element?.querySelector<HTMLElement>(".xterm-screen");

      measured = { width: (screen?.clientWidth ?? 0) / terminal.cols, height: (screen?.clientHeight ?? 0) / terminal.rows };
      queueMicrotask(() => { measured = null; });
    }

    return measured;
  };
};

type Mark = { id: string; row: number | undefined; col: number | undefined };

const spillCells = (terminal: Terminal, run: Run): number => {
  const text = rowAt(terminal.buffer.active, run.line);
  let blank = 0;

  while (blank < 2 && run.x + run.width + blank < terminal.cols && (text?.getCell(run.x + run.width + blank)?.getChars() ?? "") === "") blank += 1;

  return blank;
};

const markOf = (cell: IBufferCell, chars: string): Mark => {
  const colour = cell.isFgRGB() || cell.isFgPalette() ? cell.getFgColor() : 0;
  let row: number | undefined;
  let col: number | undefined;
  let high = 0;
  let at = 0;

  for (let i = 0; i < chars.length; i += 1) {
    const point = chars.codePointAt(i) ?? 0;

    if (point > 0xffff) i += 1;

    if (i === 0 || (point > 0xffff && i === 1)) continue;

    const mark = DIACRITICS.get(point);

    if (at === 0) row = mark;
    else if (at === 1) col = mark;
    else if (at === 2) high = mark ?? 0;

    at += 1;
  }

  return { id: String((high * 2 ** 24 + colour) >>> 0), row, col };
};

type Next = { row: number; col: number; joins: boolean };

const extend = (open: Run | null, mark: Mark): Next => {
  const row = mark.row ?? open?.row ?? 0;
  const col = mark.col ?? (open ? open.col + open.width : 0);

  return { row, col, joins: open !== null && open.id === mark.id && open.row === row && open.col + open.width === col };
};

const runsOnLine = (terminal: Terminal, line: number, cell: IBufferCell, runs: Run[]) => {
  const text = rowAt(terminal.buffer.active, line);

  if (!text?.translateToString().includes(PLACEHOLDER)) return;

  let open: Run | null = null;

  for (let x = 0; x < terminal.cols; x += 1) {
    const current = text.getCell(x, cell);
    const chars = current?.getChars() ?? "";

    if (!current || !chars.startsWith(PLACEHOLDER)) {
      open = null;
      continue;
    }

    const mark = markOf(current, chars);
    const next = extend(open, mark);

    if (open && next.joins) {
      open.width += 1;
    } else {
      open = { line, x, width: 1, id: mark.id, row: next.row, col: next.col };
      runs.push(open);
    }
  }
};

const runsIn = (terminal: Terminal, from: number, to: number): Run[] => {
  const cell = terminal.buffer.active.getNullCell();
  const runs: Run[] = [];

  for (let line = from; line < to; line += 1) runsOnLine(terminal, line, cell, runs);

  return runs;
};

const fields = (parts: string[]): Map<string, string> => new Map(parts.flatMap((part) => {
  const at = part.indexOf("=");

  return at > 0 ? [[part.slice(0, at), part.slice(at + 1)] as const] : [];
}));

const extentReach = (terminal: Terminal) => {
  let scanned: IMarker | undefined;

  return {
    grow: (known: Map<string, Known>) => {
      const buffer = terminal.buffer.active;
      const from = scanned && !scanned.isDisposed ? Math.max(0, scanned.line - terminal.rows) : 0;

      for (const run of runsIn(terminal, from, buffer.length)) {
        const entry = known.get(run.id);

        if (!entry) continue;
        entry.cols = Math.max(entry.cols ?? 0, run.col + run.width);
        entry.rows = Math.max(entry.rows ?? 0, run.row + 1);
      }

      scanned?.dispose();
      scanned = terminal.registerMarker(buffer.length - 1 - (buffer.baseY + buffer.cursorY));
    },
    restart: () => {
      scanned?.dispose();
      scanned = undefined;
    },
  };
};

const streamScheduler = (reconcile: (streaming: boolean) => void, everyFrame: boolean) => {
  let frame: number | null = null;
  let timer = false;
  let busy = 0;
  let wrote = false;

  const run = () => {
    frame = null;
    timer = false;
    busy = wrote ? busy + 1 : 0;
    wrote = false;

    const streaming = busy > BUSY_FRAMES;

    reconcile(streaming);

    if (streaming) schedule();
  };

  const schedule = () => {
    if (frame !== null) return;
    timer = !everyFrame && busy > BUSY_FRAMES;
    frame = timer ? window.setTimeout(run, STREAM_MS) : requestAnimationFrame(run);
  };

  return {
    schedule,
    written: () => {
      wrote = true;
      schedule();
    },
    cancel: () => {
      if (frame !== null) {
        if (timer) clearTimeout(frame);
        else cancelAnimationFrame(frame);
      }

      frame = null;
      timer = false;
    },
  };
};

const runSlice = (run: Run, path: string, spill: number, whole: { cols: number; rows: number }): Slice => ({ element: `${run.id}:${run.row}:${run.col}:${run.width}:${path}`, key: `${run.line}:${run.x}:${run.width}:${run.id}:${run.row}:${run.col}:${spill}`, line: run.line, x: run.x, width: run.width, height: 1, path, spill, part: { col: run.col, row: run.row, ...whole } });

const directSlice = (direct: Direct): Slice => ({ element: `direct:${direct.id}:${direct.place}:${direct.path}`, key: `direct:${direct.seq}`, line: direct.marker.line, x: direct.x, width: direct.width, height: direct.to - direct.from, path: direct.path, part: { col: 0, row: direct.from, cols: direct.width, rows: direct.rows } });

const sizeIn = (keys: Map<string, string>): { cols: number; rows: number } | null => {
  const cols = Number(keys.get("c"));
  const rows = Number(keys.get("r"));

  return cols > 0 && rows > 0 ? { cols, rows } : null;
};

const isVirtual = (keys: Map<string, string>): boolean => keys.get("U") === "1";

const isPutAtCursor = (keys: Map<string, string>): boolean => !isVirtual(keys) && (keys.get("a") === "T" || keys.get("a") === "p");

const createPlacements = (terminal: Terminal) => {
  let known = new Map<string, Known>();
  let directs: Direct[] = [];
  let sequence = 0;
  const reach = extentReach(terminal);

  const slices: Slice[] = [];

  const wanted = (): Slice[] => {
    const top = terminal.buffer.active.viewportY;

    slices.length = 0;

    if (known.size > 0) {
      reach.grow(known);

      for (const run of runsIn(terminal, top, top + terminal.rows)) {
        const entry = known.get(run.id);
        const whole = entry?.cols !== undefined && entry.rows !== undefined ? { cols: entry.cols, rows: entry.rows } : null;

        if (entry && whole) slices.push(runSlice(run, entry.path, spillCells(terminal, run), whole));
      }
    }

    directs = directs.filter(direct => !direct.marker.isDisposed);

    for (const direct of directs) if (direct.marker.line + direct.to - direct.from > top && direct.marker.line < top + terminal.rows) slices.push(directSlice(direct));

    return slices;
  };

  const forget = (keep: (direct: Direct) => boolean) => {
    for (const direct of directs) if (!keep(direct)) direct.marker.dispose();

    directs = directs.filter(keep);
  };

  const put = (id: string, path: string, { cols, rows }: { cols: number; rows: number }, keys: Map<string, string>) => {
    const marker = terminal.registerMarker(0);
    const placement = keys.get("p") ?? "0";

    if (!marker) return;

    forget(direct => direct.id !== id || direct.place !== placement);
    sequence += 1;
    directs.push({ seq: sequence, id, place: placement, marker, x: terminal.buffer.active.cursorX, width: cols, from: Number(keys.get("from") ?? 0), to: Number(keys.get("to") ?? rows), rows, path });

    if (keys.get("C") !== "1") advance(terminal, cols, rows);
  };

  const place = (parts: string[]) => {
    const keys = fields(parts);
    const id = keys.get("i") ?? "0";
    const path = keys.get("path");
    const size = sizeIn(keys);

    if (path !== undefined) known.set(id, { path, ...(isVirtual(keys) ? size : null) });

    const entry = known.get(id);

    if (entry && size && isPutAtCursor(keys)) put(id, entry.path, size, keys);
  };

  const remove = (parts: string[]) => {
    const keys = fields(parts);
    const id = keys.get("i");

    switch (keys.get("d") ?? "a") {
      case "a":
      case "A":
        forget(() => false);
        known.clear();
        break;
      case "i":
      case "I":
        if (id === undefined) break;

        forget(direct => direct.id !== id || (keys.has("p") && direct.place !== keys.get("p")));

        if (!keys.has("p")) known.delete(id);

        break;
      default:
    }
  };

  return {
    wanted,
    place,
    remove,
    restart: (pictures: Record<string, string> | null | undefined) => {
      forget(() => false);
      known = new Map(Object.entries(pictures ?? {}).map(([id, path]) => [id, { path }]));
      reach.restart();
    },
  };
};

const createDrawn = (terminal: Terminal) => {
  const blobs = blobStore();
  const cellSize = cellSizer(terminal);
  const shown = new Map<string, { decoration: IDecoration; marker: IMarker; cover: IDecoration | undefined; element: string }>();

  const draw = (slice: Slice, movedFrom: string | undefined) => {
    const buffer = terminal.buffer.active;
    const marker = terminal.registerMarker(slice.line - (buffer.baseY + buffer.cursorY));

    if (!marker) return;

    const decoration = terminal.registerDecoration({ marker, x: slice.x, width: slice.width, height: slice.height, layer: "top" });

    if (!decoration) {
      marker.dispose();

      return;
    }

    if (movedFrom !== undefined) shown.get(movedFrom)?.cover?.dispose();

    decoration.onRender((element) => {
      showInAlternate(terminal, element, marker, slice, cellSize);

      if (element.firstChild) return;

      element.classList.add("terminal-picture-cells");

      const moved = movedFrom === undefined ? null : shown.get(movedFrom)?.decoration.element?.querySelector("img");
      const image = moved ?? pictureElement(slice, blobs);

      sizeElement(image, slice);
      element.append(image);

      if (movedFrom !== undefined) release(movedFrom);
    });

    const cover = slice.spill ? terminal.registerDecoration({ marker, x: slice.x + slice.width, width: slice.spill, height: slice.height, layer: "top" }) : undefined;

    cover?.onRender((element) => {
      element.classList.add("terminal-picture-spill");
      showInAlternate(terminal, element, marker, { x: slice.x + slice.width, width: slice.spill ?? 0, height: slice.height }, cellSize);
    });
    shown.set(slice.key, { decoration, marker, cover, element: slice.element });
  };

  const release = (key: string) => {
    const entry = shown.get(key);

    entry?.decoration.element?.querySelector("img")?.removeAttribute("src");
    entry?.decoration.dispose();
    entry?.cover?.dispose();
    entry?.marker.dispose();
    shown.delete(key);
  };

  let inView = new Set<string>();
  let seen = new Set<string>();
  const current = new Set<string>();
  const liveElements = new Set<string>();

  const reconcile = (wantedNow: readonly Slice[], streaming: boolean) => {
    [seen, inView] = [inView, seen];
    inView.clear();
    current.clear();
    liveElements.clear();

    for (const slice of wantedNow) {
      current.add(slice.key);
      liveElements.add(slice.element);
      inView.add(slice.element);
    }

    const moved = new Map<string, string>();

    for (const [key, { element }] of shown) {
      if (current.has(key)) continue;

      if (liveElements.has(element) && !moved.has(element)) moved.set(element, key);
      else release(key);
    }

    for (const slice of wantedNow) {
      const from = moved.get(slice.element);

      if (shown.has(slice.key) || (streaming && !seen.has(slice.element))) continue;

      moved.delete(slice.element);
      draw(slice, from);
    }

    moved.forEach(release);

    blobs.retain(liveElements);
  };

  return { reconcile, clear: () => reconcile([], false) };
};

export const attachPictures = (terminal: Terminal) => {
  const placements = createPlacements(terminal);
  const drawn = createDrawn(terminal);
  const scheduler = streamScheduler((streaming) => drawn.reconcile(placements.wanted(), streaming), terminal.options.scrollback === 0);
  const { schedule } = scheduler;

  const handler = terminal.parser.registerOscHandler(7503, (data) => {
    const [verb, ...parts] = data.split(";");

    if (verb === "picture") placements.place(parts);
    else if (verb === "delete") placements.remove(parts);
    else return true;

    schedule();

    return true;
  });

  const listeners = [terminal.onWriteParsed(scheduler.written), terminal.onScroll(schedule), terminal.onResize(schedule)];

  return {
    setKnown: (pictures: Record<string, string> | null | undefined) => {
      placements.restart(pictures);
      schedule();
    },
    dispose: () => {
      scheduler.cancel();
      handler.dispose();
      listeners.forEach(listener => listener.dispose());
      placements.restart(null);
      drawn.clear();
    },
  };
};
