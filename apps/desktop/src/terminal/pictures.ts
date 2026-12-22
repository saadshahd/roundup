import type { IBufferCell, IDecoration, IMarker, Terminal } from "@xterm/xterm";
import { pictureUrl } from "../app/tauri";
import { DIACRITICS } from "./pictureDiacritics";
import { rowAt } from "./rows";

const PLACEHOLDER = String.fromCodePoint(0x10eeee);

type Known = { path: string; cols?: number; rows?: number };

/** A picture's rectangle of cells on one buffer line, and which part of the whole picture it shows. */
type Slice = { key: string; element: string; line: number; x: number; width: number; height: number; path: string; spill?: number; part: { col: number; row: number; cols: number; rows: number } };

type Direct = { seq: number; id: string; place: string; marker: IMarker; x: number; width: number; height: number; path: string };

type Run = { line: number; x: number; width: number; id: string; row: number; col: number };

type Core = { _core: { _bufferService: { buffer: { x: number } }; _inputHandler: { lineFeed(): boolean } } };

const hasCore = (terminal: Terminal): terminal is Terminal & Core => "_core" in terminal;

/** The Kitty spec moves the cursor past a placement unless `C=1`: right of its last column, on its last row. */
const advance = (terminal: Terminal, cols: number, rows: number) => {
  // SAFETY: pinned xterm 6.1 keeps the cursor on `_core._bufferService.buffer` and moves a line through `_core._inputHandler.lineFeed`.
  if (!hasCore(terminal)) return;

  const { _core: core } = terminal;

  for (let line = 1; line < rows; line += 1) core._inputHandler.lineFeed();

  core._bufferService.buffer.x = Math.min(core._bufferService.buffer.x + cols, terminal.cols - 1);
};

type Blobs = { acquire: (path: string, owner: string) => Promise<string | null>; release: (owner: string) => void; retain: (live: ReadonlySet<string>) => void };

/**
 * WebKit keeps the decoded bitmap of an `asset:` image in its memory cache after the element is gone.
 * A picture is read once per path into a blob URL that is revoked when its last element leaves the viewport, so nothing outlives the view.
 */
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

/** The element for one slice: the whole picture, offset so the slice's cells show their part. */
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

/**
 * xterm hides a decoration while the alternate buffer is active and stops placing it, and a fullscreen program such as Claude Code draws there.
 * `showInAlternate` shows the cells in the alternate buffer's viewport at the size xterm would give them; the normal buffer stays xterm's.
 */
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

/** One layout read of the screen's size serves every slice drawn in the same task. */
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

/** The glyph of a placeholder paints up to two cells right of its own: how many of the two cells after a run are blank, and so covered with the picture's decoration (program text there stays). */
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

/** U5984b: the placeholder runs of buffer lines `from` up to `to`: consecutive cells with one image id (the foreground colour) whose column diacritics count up on one row diacritic. */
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

/** A replay writes in every frame: after BUSY_FRAMES of them in a row the viewport is reconciled once per STREAM_MS, and a picture draws only once its slice stayed in view across two of those reconciles, since pictures that scroll past within one would be drawn and released unseen. */
const streamScheduler = (reconcile: (streaming: boolean) => void) => {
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
    timer = busy > BUSY_FRAMES;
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

const directSlice = (direct: Direct): Slice => ({ element: `direct:${direct.seq}`, key: `direct:${direct.seq}`, line: direct.marker.line, x: direct.x, width: direct.width, height: direct.height, path: direct.path, part: { col: 0, row: 0, cols: direct.width, rows: direct.height } });

/**
 * U5984b–e: draws the pictures the Daemon's `OSC 7503` names over the cells the program reserved: each run of U+10EEEE placeholder cells, and a direct placement's `c`×`r` cells at the cursor.
 * An element exists only for a picture in a visible row; a picture whose file fails to load leaves the cells as the program drew them.
 */
export const attachPictures = (terminal: Terminal) => {
  let known = new Map<string, Known>();
  let directs: Direct[] = [];
  let sequence = 0;
  const blobs = blobStore();
  const reach = extentReach(terminal);
  const cellSize = cellSizer(terminal);
  const shown = new Map<string, { decoration: IDecoration; marker: IMarker; cover: IDecoration | undefined }>();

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

    for (const direct of directs) if (direct.marker.line + direct.height > top && direct.marker.line < top + terminal.rows) slices.push(directSlice(direct));

    return slices;
  };

  const draw = (slice: Slice) => {
    const buffer = terminal.buffer.active;
    const marker = terminal.registerMarker(slice.line - (buffer.baseY + buffer.cursorY));

    if (!marker) return;

    const decoration = terminal.registerDecoration({ marker, x: slice.x, width: slice.width, height: slice.height, layer: "top" });

    if (!decoration) {
      marker.dispose();

      return;
    }

    decoration.onRender((element) => {
      showInAlternate(terminal, element, marker, slice, cellSize);

      if (element.firstChild) return;

      element.classList.add("terminal-picture-cells");
      element.append(pictureElement(slice, blobs));
    });

    const cover = slice.spill ? terminal.registerDecoration({ marker, x: slice.x + slice.width, width: slice.spill, height: slice.height, layer: "top" }) : undefined;

    cover?.onRender((element) => {
      element.classList.add("terminal-picture-spill");
      showInAlternate(terminal, element, marker, { x: slice.x + slice.width, width: slice.spill ?? 0, height: slice.height }, cellSize);
    });
    shown.set(slice.key, { decoration, marker, cover });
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

  const reconcile = (streaming: boolean) => {
    const wantedNow = wanted();

    [seen, inView] = [inView, seen];
    inView.clear();
    current.clear();
    liveElements.clear();

    for (const slice of wantedNow) {
      current.add(slice.key);
      liveElements.add(slice.element);

      if (streaming) inView.add(slice.key);
    }

    for (const key of shown.keys()) if (!current.has(key)) release(key);

    for (const slice of wantedNow) if (!shown.has(slice.key) && (!streaming || seen.has(slice.key))) draw(slice);

    blobs.retain(liveElements);
  };

  const scheduler = streamScheduler(reconcile);
  const { schedule } = scheduler;

  const forget = (keep: (direct: Direct) => boolean) => {
    for (const direct of directs) if (!keep(direct)) { release(`direct:${direct.seq}`); direct.marker.dispose(); }

    directs = directs.filter(keep);
  };

  const place = (parts: string[]) => {
    const keys = fields(parts);
    const id = keys.get("i") ?? "0";
    const path = keys.get("path");
    const cols = Number(keys.get("c"));
    const rows = Number(keys.get("r"));

    if (path !== undefined) {
      const entry: Known = { path };

      if (cols > 0 && rows > 0 && keys.get("U") === "1") {
        entry.cols = cols;
        entry.rows = rows;
      }

      known.set(id, entry);
    }

    const entry = known.get(id);
    const action = keys.get("a");

    if (!entry || keys.get("U") === "1" || (action !== "T" && action !== "p") || !(cols > 0 && rows > 0)) return schedule();

    const buffer = terminal.buffer.active;
    const marker = terminal.registerMarker(0);
    const placement = keys.get("p") ?? "0";

    if (!marker) return;

    forget(direct => direct.id !== id || direct.place !== placement);
    sequence += 1;
    directs.push({ seq: sequence, id, place: placement, marker, x: buffer.cursorX, width: cols, height: rows, path: entry.path });

    if (keys.get("C") !== "1") advance(terminal, cols, rows);

    schedule();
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

    schedule();
  };

  const handler = terminal.parser.registerOscHandler(7503, (data) => {
    const [verb, ...parts] = data.split(";");

    if (verb === "picture") place(parts);
    else if (verb === "delete") remove(parts);

    return true;
  });

  const listeners = [terminal.onWriteParsed(scheduler.written), terminal.onScroll(schedule), terminal.onResize(schedule)];

  return {
    /** U5984d: a snapshot lists the pictures its screen still references: the screen's placeholder cells find them again. */
    setKnown: (pictures: Record<string, string> | null | undefined) => {
      forget(() => false);
      known = new Map(Object.entries(pictures ?? {}).map(([id, path]) => [id, { path }]));
      reach.restart();
      schedule();
    },
    dispose: () => {
      scheduler.cancel();
      handler.dispose();
      listeners.forEach(listener => listener.dispose());
      forget(() => false);

      for (const key of shown.keys()) release(key);

      blobs.retain(new Set());
      reach.restart();
    },
  };
};
