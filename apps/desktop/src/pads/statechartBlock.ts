import type { PanOnScrollMode, PanZoomInstance, Viewport, XYPanZoom, getViewportForBounds } from "@xyflow/system";
import * as v from "valibot";
import type { Layout, LayoutGraph, Point, Size } from "../ui/graphLayout";
import { copy } from "./copy";
import { padDrawingColour } from "./drawingColours";
import "./statechartBlock.css";
import { mountDelivery } from "./blockSend";
import type { BlockSend } from "./blockSend";
import { showUnreadable } from "./visualBlocks";
import type { VisualMount } from "./visualBlocks";

const Block = v.object({
  summary: v.string(),
  writtenBy: v.string(),
  rules: v.array(v.object({ id: v.string(), name: v.string(), verdict: v.picklist(["holds", "broken"]) })),
  states: v.array(v.object({ id: v.string(), label: v.string(), colour: v.optional(v.string()), values: v.record(v.string(), v.string()), breaks: v.array(v.string()) })),
  start: v.string(),
  steps: v.array(v.object({ from: v.string(), to: v.string(), label: v.string() })),
  stopped: v.string(),
});

export type Statechart = v.InferOutput<typeof Block>;

/** One distinct step: the first of the steps that share a `from`, `to` and `label`. */
type Move = { key: string; from: string; to: string; label: string };

/** The steps between one pair of states, drawn as one line with a label row each. */
type Line = { key: string; from: string; to: string; moves: Move[] };

type Rect = Point & Size;

export type { Layout };

export type MachineConfig = { id: string; initial: string; states: Record<string, { on: Record<string, string> }> };

export type StepActor = { start(): void; send(event: { type: string }): void; stop(): void; getSnapshot(): { value: unknown } };

/** The calls the Pad makes of XState, of the layout library (elkjs) and of the viewport library (`@xyflow/system`). */
export type StatechartApi = {
  /** A machine whose states each list the events they take and the state each leads to; the call returns what makes a running actor of it. */
  createMachine(config: MachineConfig): () => StepActor;
  /** Places each box (`[id, size]`), routes each line and centres its label where it is clear of boxes and other lines; `moves` are `[key, from, to, label size]`. */
  layout: LayoutGraph;
  XYPanZoom: typeof XYPanZoom;
  getViewportForBounds: typeof getViewportForBounds;
  panOnScrollMode: PanOnScrollMode;
};

const MIN = { state: { width: 96, height: 36 }, label: { width: 24, height: 20 }, view: { height: 360, tallest: 520, width: 600 } };

const PAD = 24;

const BAR = 72;

const STEP_MS = 1000;

const CAMERA_MS = 400;

const still = () => window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches === true;

const ms = (n: number) => (still() ? 0 : n);

const ZOOM = { min: 0.1, max: 2, aim: 1.25, button: 1.25 };

type LayoutFailure = Error | string | undefined;

/** The first line of a layout failure's message, empty when it has none. */
const firstCauseLine = (failure: LayoutFailure) =>
  (failure instanceof Error ? failure.message : (failure ?? "")).split("\n")[0]?.trim() ?? "";

/** The block's object, or the first failure in words. */
export const readStatechart = (text: string): { chart: Statechart } | { cause: string } => {
  let json: unknown;

  try {
    json = JSON.parse(text);
  } catch {
    return { cause: copy.statechartNotJson };
  }

  const parsed = v.safeParse(Block, json);

  if (!parsed.success) return { cause: copy.statechartField(v.getDotPath(parsed.issues[0]) ?? "block") };
  const chart = parsed.output;
  const states = new Set(chart.states.map((state) => state.id));
  const rules = new Set(chart.rules.map((rule) => rule.id));

  if (!states.has(chart.start)) return { cause: copy.statechartNoState("start", chart.start) };

  for (const step of chart.steps)
    for (const end of [step.from, step.to]) if (!states.has(end)) return { cause: copy.statechartNoState("steps", end) };

  for (const state of chart.states)
    for (const rule of state.breaks) if (!rules.has(rule)) return { cause: copy.statechartNoRule(state.id, rule) };

  return { chart };
};

const movesOf = (chart: Statechart) => {
  const moves: Move[] = [];

  for (const step of chart.steps)
    if (!moves.some((move) => move.from === step.from && move.to === step.to && move.label === step.label)) moves.push({ ...step, key: `m${moves.length}` });

  return moves;
};

const linesOf = (moves: Move[]) => {
  const lines: Line[] = [];

  for (const move of moves) {
    const line = lines.find((candidate) => candidate.from === move.from && candidate.to === move.to);

    if (line) line.moves.push(move);
    else lines.push({ key: `l${lines.length}`, from: move.from, to: move.to, moves: [move] });
  }

  return lines;
};

/** The moves of the shortest way from `from` to `to`; the first in the block's order among equals. Undefined when `to` cannot be reached. */
const wayTo = (moves: Move[], from: string, to: string) => {
  const reached = new Map<string, Move[]>([[from, []]]);
  const queue = [from];

  for (const at of queue) {
    const way = reached.get(at) ?? [];

    if (at === to) return way;

    for (const move of moves.filter((candidate) => candidate.from === at))
      if (!reached.has(move.to)) {
        reached.set(move.to, [...way, move]);
        queue.push(move.to);
      }
  }

  return undefined;
};

const union = (rects: Rect[]): Rect => {
  const left = Math.min(...rects.map((rect) => rect.x));
  const top = Math.min(...rects.map((rect) => rect.y));

  return { x: left, y: top, width: Math.max(...rects.map((rect) => rect.x + rect.width)) - left, height: Math.max(...rects.map((rect) => rect.y + rect.height)) - top };
};

const element = <Tag extends keyof HTMLElementTagNameMap>(tag: Tag, className?: string, text?: string) => {
  const node = document.createElement(tag);

  if (className) node.className = className;

  if (text !== undefined) node.textContent = text;

  return node;
};

const button = (label: string, onClick: () => void) => {
  const node = element("button", undefined, label);

  node.type = "button";
  node.dataset.button = "quiet";
  // listener-owner: the button belongs to a block's host, which the Pad drops with it.
  node.addEventListener("click", () => {
    if (node.getAttribute("aria-disabled") !== "true") onClick();
  });

  return node;
};

/** A glyph button named for assistive tech by `name`. */
const glyph = (text: string, name: string, onClick: () => void) => {
  const node = button(text, onClick);

  node.setAttribute("aria-label", name);

  return node;
};

/** A control that cannot act stays focusable and says why as its title; its click does nothing. */
const setDisabled = (node: HTMLElement, off: boolean, reason = "") => {
  if (off) node.setAttribute("aria-disabled", "true");
  else node.removeAttribute("aria-disabled");

  if (off && reason) node.title = reason;
  else node.removeAttribute("title");
};

const svgNS = "http://www.w3.org/2000/svg";

const svgNode = <Tag extends keyof SVGElementTagNameMap>(tag: Tag, attributes: Record<string, string>) => {
  const node = document.createElementNS(svgNS, tag);

  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);

  return node;
};

/** A glyph button drawn as an icon. */
const iconGlyph = (icon: SVGElement, name: string, onClick: () => void) => {
  const node = glyph("", name, onClick);

  node.append(icon);

  return node;
};

/** SC15: lucide `scan`, the fit control's icon. */
const scanIcon = () => {
  const icon = svgNode("svg", { viewBox: "0 0 24 24", width: "16", height: "16", fill: "none", stroke: "currentColor", "stroke-width": "1.75", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" });

  for (const d of ["M3 7V5a2 2 0 0 1 2-2h2", "M17 3h2a2 2 0 0 1 2 2v2", "M21 17v2a2 2 0 0 1-2 2h-2", "M7 21H5a2 2 0 0 1-2-2v-2"]) icon.append(svgNode("path", { d }));

  return icon;
};

const arrowhead = (id: string, className: string) => {
  const marker = svgNode("marker", { id, viewBox: "0 0 10 10", refX: "9", refY: "5", markerWidth: "8", markerHeight: "8", orient: "auto-start-reverse" });

  marker.append(svgNode("path", { d: "M0 0L10 5L0 10z", class: className }));

  return marker;
};

/** A spline's points (start, two controls per segment, end) as a path; any other count of points as straight segments. */
const pathOf = (route: Point[]) => {
  const [first, ...rest] = route;

  if (!first) return "";
  const spline = route.length >= 4 && (route.length - 1) % 3 === 0;
  const text = (point: Point) => `${point.x} ${point.y}`;

  if (!spline) return `M${text(first)}${rest.map((point) => `L${text(point)}`).join("")}`;

  return `M${text(first)}${Array.from({ length: rest.length / 3 }, (_, at) => `C${rest.slice(at * 3, at * 3 + 3).map(text).join(",")}`).join("")}`;
};

/** The four actions of the viewer a surface may draw itself: the Changes view draws Details as an icon button named by its words. */
export type Control = "details";

export type Controls = (control: Control, label: string, run: () => void) => HTMLButtonElement;

const wordControls: Controls = (_, label, run) => button(label, run);

type StateBlock = Statechart["states"][number];

type RuleBlock = Statechart["rules"][number];

type Replay = { way: Move[]; rule: string | undefined; step: number; playing: boolean };

/** The nodes the viewer repaints from the machine's state and the replay. */
type View = {
  stateOf: Map<string, StateBlock>;
  lines: Line[];
  stopped: string;
  labelOf: (id: string) => string;
  breaksOf: (id: string) => string[];
  canvas: HTMLElement;
  bar: HTMLElement;
  stepText: HTMLElement;
  caption: HTMLElement;
  run: HTMLElement;
  back: HTMLElement;
  forward: HTMLElement;
  toggle: HTMLElement;
  details: HTMLElement;
  states: Map<string, HTMLButtonElement>;
  lineNodes: Map<string, SVGPathElement>;
  labelNodes: Map<string, HTMLElement>;
  rows: Map<string, { row: HTMLElement; number: HTMLElement }>;
  cards: Map<string, HTMLElement>;
};

const paintChart = (view: View, at: string, replay: Replay | undefined) => {
  const way = replay?.way ?? [];
  const onStates = new Set(way.flatMap((move) => [move.from, move.to]));
  const onMoves = new Set(way.map((move) => move.key));
  const breaking = new Set(view.stateOf.get(at)?.breaks ?? []);

  view.canvas.classList.toggle("is-replaying", replay !== undefined);

  for (const [id, node] of view.states) {
    node.classList.toggle("is-lit", id === at);
    node.classList.toggle("is-on", onStates.has(id));
    node.toggleAttribute("aria-current", id === at);
  }

  for (const line of view.lines) {
    const on = line.moves.some((move) => onMoves.has(move.key));

    view.lineNodes.get(line.key)?.classList.toggle("is-on", on);
    view.lineNodes.get(line.key)?.setAttribute("marker-end", `url(#statechart-head${on ? "-on" : ""})`);
    view.labelNodes.get(line.key)?.classList.toggle("is-on", on);
  }

  for (const [key, { row, number }] of view.rows) {
    const index = way.findIndex((move) => move.key === key);

    row.classList.toggle("is-on", index >= 0);
    number.textContent = index >= 0 ? String(index + 1) : "";
  }

  for (const [id, card] of view.cards) card.classList.toggle("is-outlined", replay !== undefined && breaking.has(id));
};

const paintSteps = (view: View, at: string, replay: Replay | undefined) => {
  const way = replay?.way ?? [];
  const breaking = (view.stateOf.get(at)?.breaks.length ?? 0) > 0;

  view.stepText.textContent = replay ? copy.statechartStep(replay.step, way.length, way[replay.step - 1]?.label ?? copy.statechartAtStart, view.labelOf(at)) : "";
  view.caption.textContent = replay && breaking ? copy.statechartBreaks(view.breaksOf(at).join(", ")) : "";
};

const paintBar = (view: View, at: string, replay: Replay | undefined) => {
  const playing = replay?.playing === true;

  view.bar.hidden = replay === undefined;
  paintSteps(view, at, replay);
  view.run.textContent = playing ? "⏸" : "▶";
  view.run.setAttribute("aria-label", playing ? copy.statechartPause : copy.statechartPlay);
  setDisabled(view.back, (replay?.step ?? 0) <= 0);
  setDisabled(view.forward, (replay?.step ?? 0) >= (replay?.way.length ?? 0));
};

const paintDetails = (view: View, at: string, opened: boolean) => {
  view.toggle.setAttribute("aria-expanded", String(opened));

  if (!opened) return view.details.replaceChildren();
  const values = element("dl", "statechart-values");
  const here = view.stateOf.get(at);

  for (const [name, value] of Object.entries(here?.values ?? {})) values.append(element("dt", undefined, name), element("dd", undefined, value));
  view.details.replaceChildren(element("p", "statechart-state-label", here?.label ?? ""), values, element("p", "statechart-stopped", view.stopped));
};

/** A rule's card; a broken rule gets the button that replays a way to a state that breaks it, disabled with its reason when none is reachable. */
const ruleCard = (rule: RuleBlock, reachable: boolean, play: () => void) => {
  const card = element("div", `statechart-rule is-${rule.verdict}`);

  card.dataset.rule = rule.id;
  card.append(element("span", "statechart-verdict", rule.verdict === "broken" ? copy.statechartBreak : copy.statechartHold), element("span", "statechart-name", rule.name));

  if (rule.verdict === "broken") {
    const replayBreak = button(copy.statechartReplay, play);
    const reason = element("span", "statechart-reason");

    replayBreak.dataset.button = "primary";
    setDisabled(replayBreak, !reachable, copy.statechartNoBreakReachable);
    reason.textContent = reachable ? "" : copy.statechartNoBreakReachable;
    card.append(replayBreak, reason);
  }

  return card;
};

const stateButton = (state: StateBlock, broken: string[], play: () => void) => {
  const node = button("", play);

  node.className = "statechart-state";
  node.dataset.state = state.id;
  node.removeAttribute("data-button");

  const drawn = state.colour ? padDrawingColour(state.colour) : null;

  if (drawn) {
    node.style.backgroundColor = drawn.fill;
    node.style.color = drawn.ink;
  }

  if (state.breaks.length > 0) {
    node.classList.add("is-red");
    node.setAttribute("aria-label", copy.statechartStateBreaks(state.label, broken.join(", ")));
    node.append(element("span", "statechart-mark", "!"), element("span", undefined, state.label));
    node.children[0]?.setAttribute("aria-hidden", "true");
  } else node.textContent = state.label;

  return node;
};

/** A line label's row for one step, with the badge that carries its number in a replay. */
const rowOf = (move: Move) => {
  const number = element("b", "statechart-number");
  const row = element("span", "statechart-row");

  row.append(number, element("span", undefined, move.label));

  return { row, number };
};

/** Each state's and each line label's size, read from the DOM where the styles apply, before the layout places them. */
const measure = (host: HTMLElement, chart: Statechart, lines: Line[]) => {
  const probe = element("div", "statechart-probe");
  const nodes = chart.states.map((state) => [state.id, element("div", "statechart-state", state.label)] as const);

  const tags = lines.map((line) => {
    const label = element("div", "statechart-label");

    label.append(...line.moves.map((move) => rowOf(move).row));

    return [line.key, label] as const;
  });

  probe.setAttribute("aria-hidden", "true");
  probe.append(...nodes.map(([, node]) => node), ...tags.map(([, node]) => node));
  host.append(probe);

  const read = (node: HTMLElement, min: Size): Size => ({ width: Math.max(min.width, Math.ceil(node.offsetWidth)), height: Math.max(min.height, Math.ceil(node.offsetHeight)) });
  const measured = { states: new Map(nodes.map(([id, node]) => [id, read(node, MIN.state)])), labels: new Map(tags.map(([key, node]) => [key, read(node, MIN.label)])) };

  probe.remove();

  return measured;
};

const startPanZoom = (api: StatechartApi, pane: HTMLElement, fit: Viewport, place: (transform: [number, number, number]) => void) => {
  const panZoom = api.XYPanZoom({
    domNode: pane,
    minZoom: ZOOM.min,
    maxZoom: ZOOM.max,
    viewport: fit,
    translateExtent: [[-Infinity, -Infinity], [Infinity, Infinity]],
    onDraggingChange: () => {},
  });

  panZoom.update({
    noWheelClassName: "nowheel",
    noPanClassName: "nopan",
    preventScrolling: false,
    panOnScroll: false,
    panOnDrag: true,
    panOnScrollMode: api.panOnScrollMode,
    panOnScrollSpeed: 0.5,
    userSelectionActive: false,
    zoomOnPinch: true,
    zoomOnScroll: false,
    zoomOnDoubleClick: false,
    zoomActivationKeyPressed: false,
    lib: "roundup",
    onTransformChange: place,
    connectionInProgress: false,
    paneDragThreshold: 1,
  });
  place([fit.x, fit.y, fit.zoom]);

  return panZoom;
};

type Camera = { panZoom: PanZoomInstance; rects: Map<string, Rect>; fit: Viewport; size: Size };

/** What laying the chart out needs of the mounted block. */
type Stage = {
  api: StatechartApi;
  host: HTMLElement;
  chart: Statechart;
  lines: Line[];
  view: View;
  frame: HTMLElement;
  paint: () => void;
  alive: () => boolean;
  setCamera: (camera: Camera) => void;
};

/** VF1: the block grows into the full-window layer and leaves it; the camera refits to the room it has and returns to where it was. */
const fullScreenResize = (api: StatechartApi, frame: HTMLElement, cameraOf: () => Camera | undefined) => {
  let inline: { viewport: Viewport; fit: Viewport; size: Size; height: string } | undefined;

  const resize = (camera: Camera, open: boolean) => {
    if (open && !inline) {
      inline = { viewport: camera.panZoom.getViewport(), fit: camera.fit, size: camera.size, height: frame.style.height };
      frame.style.height = "";
      const size = { width: frame.clientWidth || camera.size.width, height: frame.clientHeight || camera.size.height };

      camera.size = size;
      camera.fit = api.getViewportForBounds(union([...camera.rects.values()]), size.width, size.height, ZOOM.min, ZOOM.aim, PAD);
      void camera.panZoom.setViewport(camera.fit, { duration: 0 });
    } else if (!open && inline) {
      frame.style.height = inline.height;
      camera.size = inline.size;
      camera.fit = inline.fit;
      void camera.panZoom.setViewport(inline.viewport, { duration: 0 });
      inline = undefined;
    }
  };

  return (event: Event) => {
    const camera = cameraOf();

    if (camera && event instanceof CustomEvent) resize(camera, event.detail?.open === true);
  };
};

const machineOf = (chart: Statechart, moves: Move[]): MachineConfig => ({
  id: "statechart",
  initial: chart.start,
  states: Object.fromEntries(chart.states.map((state) => [state.id, { on: Object.fromEntries(moves.flatMap((move) => (move.from === state.id ? [[move.key, move.to]] : []))) }])),
});

/** The question SC12 puts in the Ask bar: why the replayed way ends where it does. */
const askOf = (chart: Statechart, view: View, ruleName: Map<string, string>, replay: Replay | undefined) => {
  const way = replay?.way ?? [];
  const end = way.at(-1)?.to ?? chart.start;
  const path = [view.labelOf(chart.start), ...way.map((move) => `(${move.label}) ${view.labelOf(move.to)}`)].join(" → ");
  const rule = replay?.rule ?? view.stateOf.get(end)?.breaks[0];

  return `${rule ? copy.statechartWhyBreaks(view.labelOf(end), ruleName.get(rule) ?? rule) : copy.statechartWhyReach(view.labelOf(end))} ${copy.statechartPath(path)}`;
};

const onReplayKeys = (frame: HTMLElement, replayOf: () => Replay | undefined, stepTo: (step: number) => void, clear: () => void) => {
  // listener-owner: the frame belongs to this block's host, which the Pad drops with it.
  frame.addEventListener("keydown", (event) => {
    const replay = replayOf();

    if (!replay || event.defaultPrevented) return;
    const { step } = replay;
    const key = { ArrowLeft: () => stepTo(step - 1), ArrowRight: () => stepTo(step + 1), Escape: clear }[event.key];

    if (key) {
      event.preventDefault();
      key();
    }
  });
};

const showFailure = ({ frame, view, paint }: Stage, failure: LayoutFailure) => {
  const cause = firstCauseLine(failure);
  const line = element("p", "visual-error", cause ? copy.statechartLayout(cause) : copy.statechartLayoutUnknown);
  const list = element("div", "statechart-state-list");

  line.setAttribute("role", "alert");
  list.append(...view.states.values());
  frame.replaceChildren(line);
  frame.removeAttribute("tabindex");
  frame.style.height = "";
  frame.after(list, view.bar);
  paint();
};

const drawChart = ({ api, chart, lines, view, frame, paint, setCamera }: Stage, layout: Layout, sizes: Map<string, Size>, labels: Map<string, Size>, size: Size) => {
  const { canvas, states, rows, lineNodes, labelNodes, bar } = view;
  const svg = svgNode("svg", { width: String(layout.width), height: String(layout.height), "aria-hidden": "true", role: "graphics-document" });
  const defs = svgNode("defs", {});

  defs.append(arrowhead("statechart-head", "statechart-head"), arrowhead("statechart-head-on", "statechart-head-on"));
  svg.append(defs);
  canvas.style.width = `${layout.width}px`;
  canvas.style.height = `${layout.height}px`;
  canvas.append(svg);

  const rects = new Map<string, Rect>();

  for (const state of chart.states) {
    const at = layout.boxes[state.id] ?? { x: 0, y: 0 };
    const box = sizes.get(state.id) ?? MIN.state;
    const node = states.get(state.id);

    rects.set(state.id, { ...at, ...box });

    if (node) {
      node.style.cssText = `left:${at.x}px;top:${at.y}px;width:${box.width}px;height:${box.height}px`;
      canvas.append(node);
    }
  }

  for (const line of lines) {
    const route = layout.routes[line.key] ?? [];
    const mid = layout.labels[line.key] ?? route[0] ?? { x: 0, y: 0 };
    const box = labels.get(line.key) ?? MIN.label;
    const path = svgNode("path", { d: pathOf(route), class: "statechart-line", "marker-end": "url(#statechart-head)" });
    const label = element("div", "statechart-label");

    for (const move of line.moves) {
      const made = rowOf(move);

      label.append(made.row);
      rows.set(move.key, made);
    }

    label.style.cssText = `left:${mid.x - box.width / 2}px;top:${mid.y - box.height / 2}px;width:${box.width}px;height:${box.height}px`;
    lineNodes.set(line.key, path);
    labelNodes.set(line.key, label);
    svg.append(path);
    canvas.append(label);
  }

  const pane = element("div", "statechart-pane");
  const zoom = element("div", "statechart-zoom");

  pane.append(canvas);
  frame.replaceChildren(pane, zoom, bar);

  const fit = api.getViewportForBounds(union([...rects.values()]), size.width, size.height, ZOOM.min, ZOOM.aim, PAD);

  const place = ([x, y, k]: [number, number, number]) => {
    canvas.style.transform = `translate(${x}px, ${y}px) scale(${k})`;
  };

  const panZoom = startPanZoom(api, pane, fit, place);

  const camera: Camera = { panZoom, rects, fit, size };

  setCamera(camera);
  zoom.append(
    glyph("+", copy.statechartZoomIn, () => void panZoom.scaleBy(ZOOM.button, { duration: ms(200) })),
    glyph("−", copy.statechartZoomOut, () => void panZoom.scaleBy(1 / ZOOM.button, { duration: ms(200) })),
    iconGlyph(scanIcon(), copy.statechartFit, () => void panZoom.setViewport(camera.fit, { duration: ms(CAMERA_MS) })),
  );
  void panZoom.setViewport(fit, { duration: 0 });
  paint();
};

const layOutChart = async (stage: Stage) => {
  const { api, host, chart, lines, frame, alive } = stage;
  const { states: sizes, labels } = measure(host, chart, lines);
  const asked = chart.states.map((state): [string, Size] => [state.id, sizes.get(state.id) ?? MIN.state]);
  const edges = lines.map((line): [string, string, string, Size] => [line.key, line.from, line.to, labels.get(line.key) ?? MIN.label]);
  const width = frame.clientWidth || MIN.view.width;
  const fitted = (layout: Layout) => api.getViewportForBounds({ x: 0, y: 0, width: layout.width, height: layout.height }, width, MIN.view.tallest, ZOOM.min, ZOOM.aim, PAD).zoom;
  const [down, right] = await Promise.all([api.layout(asked, edges, "DOWN"), api.layout(asked, edges, "RIGHT")]);
  const layout = fitted(right) > fitted(down) ? right : down;
  const height = Math.min(MIN.view.tallest, Math.max(MIN.view.height, Math.round(layout.height * fitted(layout) + 2 * PAD)));

  if (!alive()) return;
  frame.style.height = `${height}px`;
  drawChart(stage, layout, sizes, labels, { width, height });
};

const layOut = (stage: Stage) => {
  void layOutChart(stage).catch((failure: LayoutFailure) => {
    if (stage.alive()) showFailure(stage, failure);
  });
};

/** SC1 to SC5, SC12: the block as a chart in a viewport, its states buttons that replay the way to them, run by an XState machine. */
export const mountStatechart = (api: StatechartApi, draw: Controls = wordControls, ask?: BlockSend): VisualMount => (host, { text }) => {
  host.classList.add("visual-statechart");
  const read = readStatechart(text);

  if ("cause" in read) return showUnreadable(host, text, copy.statechart(read.cause));

  const { chart } = read;
  const moves = movesOf(chart);
  const lines = linesOf(moves);
  const stateOf = new Map(chart.states.map((state) => [state.id, state]));
  const ruleName = new Map(chart.rules.map((rule) => [rule.id, rule.name]));
  const labelOf = (id: string) => stateOf.get(id)?.label ?? id;
  const breaksOf = (id: string) => (stateOf.get(id)?.breaks ?? []).map((rule) => ruleName.get(rule) ?? rule);

  const spawn = api.createMachine(machineOf(chart, moves));

  let actor = spawn();
  let replay: Replay | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let live = true;
  let opened = false;
  let camera: Camera | undefined;

  actor.start();
  const lit = () => String(actor.getSnapshot().value);

  const settle = () => {
    clearTimeout(timer);
    timer = undefined;
  };

  const restartAt = (step: number) => {
    actor.stop();
    actor = spawn();
    actor.start();

    for (const move of replay?.way.slice(0, step) ?? []) actor.send({ type: move.key });
  };

  const look = (ids: string[], bottom: number, duration = CAMERA_MS) => {
    if (!camera) return;
    const rects = ids.flatMap((id) => camera?.rects.get(id) ?? []);

    if (rects.length === 0) return;
    const { width, height } = camera.size;

    void camera.panZoom.setViewport(api.getViewportForBounds(union(rects), width, height, ZOOM.min, ZOOM.aim, { top: PAD, left: PAD, right: PAD, bottom }), { duration: ms(duration) });
  };

  const fitAll = (duration = CAMERA_MS) => camera && void camera.panZoom.setViewport(camera.fit, { duration: ms(duration) });

  const follow = () => {
    if (!replay) return fitAll();
    const move = replay.way[replay.step - 1];

    look(move ? [move.from, move.to] : [chart.start], BAR);
  };

  const pullBack = () => look([chart.start, ...(replay?.way.flatMap((move) => [move.from, move.to]) ?? [])], BAR);

  const summary = element("p", "statechart-summary", chart.summary);
  const credit = element("p", "statechart-credit", copy.statechartCredit(chart.writtenBy));
  const rules = element("div", "statechart-rules");
  const cards = new Map<string, HTMLElement>();
  const frame = element("div", "statechart-chart");
  const states = new Map<string, HTMLButtonElement>();
  const lineNodes = new Map<string, SVGPathElement>();
  const labelNodes = new Map<string, HTMLElement>();
  const rows = new Map<string, { row: HTMLElement; number: HTMLElement }>();
  const canvas = element("div", "statechart-canvas");
  const bar = element("div", "statechart-bar");
  const stepText = element("span", "statechart-step");
  const caption = element("span", "statechart-caption");
  const details = element("div", "statechart-details");

  const toggle = draw("details", copy.statechartDetails, () => {
    opened = !opened;
    paint();
  });

  const play = (way: Move[], rule?: string) => {
    settle();

    if (way.length === 0) return clear();
    replay = { way, rule, step: 0, playing: true };
    advance();
  };

  const advance = () => {
    if (!replay) return;
    replay.step += 1;
    restartAt(replay.step);
    follow();
    settle();

    if (replay.step < replay.way.length) timer = setTimeout(advance, STEP_MS);
    else {
      replay.playing = false;
      timer = setTimeout(pullBack, STEP_MS);
    }

    paint();
  };

  const clear = () => {
    settle();
    replay = undefined;
    restartAt(0);
    fitAll();
    paint();
  };

  const stepTo = (step: number) => {
    if (!replay) return;
    settle();
    replay.playing = false;
    replay.step = Math.min(replay.way.length, Math.max(0, step));
    restartAt(replay.step);
    follow();
    paint();
  };

  const toggleRun = () => {
    if (!replay) return;

    if (replay.playing) return stepTo(replay.step);

    if (replay.step >= replay.way.length) return play(replay.way, replay.rule);
    replay.playing = true;
    advance();
  };

  const wayToState = (id: string) => wayTo(moves, chart.start, id);

  const breakTarget = (rule: string) => chart.states.flatMap((state) => (state.breaks.includes(rule) ? [{ id: state.id, way: wayToState(state.id) }] : [])).find((target) => target.way !== undefined);

  const question = () => askOf(chart, view, ruleName, replay);

  const playTo = (way: Move[] | undefined, rule: string | undefined) => {
    if (way) play(way, rule);
  };

  for (const rule of chart.rules) {
    const card = ruleCard(rule, breakTarget(rule.id) !== undefined, () => playTo(breakTarget(rule.id)?.way, rule.id));

    cards.set(rule.id, card);
    rules.append(card);
  }

  for (const state of chart.states) states.set(state.id, stateButton(state, breaksOf(state.id), () => playTo(wayToState(state.id), state.breaks[0])));

  const back = glyph("←", copy.walkBack, () => stepTo((replay?.step ?? 0) - 1));
  const run = glyph("⏸", copy.statechartPause, toggleRun);
  const forward = glyph("→", copy.statechartForward, () => stepTo((replay?.step ?? 0) + 1));
  const delivery = ask ? mountDelivery() : undefined;
  const why = ask && delivery ? button(copy.statechartAskWhy, () => ask(chart.writtenBy, question(), delivery.show)) : undefined;

  const close = glyph("✕", copy.statechartClear, () => { clear(); frame.focus(); });

  stepText.setAttribute("role", "status");
  bar.append(back, run, forward, stepText, ...(why ? [why] : []), close, caption);
  bar.hidden = true;
  frame.tabIndex = 0;
  frame.setAttribute("aria-label", copy.statechartViewport);
  toggle.setAttribute("aria-expanded", "false");

  onReplayKeys(frame, () => replay, stepTo, clear);

  const view: View = { stateOf, lines, stopped: chart.stopped, labelOf, breaksOf, canvas, bar, stepText, caption, run, back, forward, toggle, details, states, lineNodes, labelNodes, rows, cards };

  const stage: Stage = { api, host, chart, lines, view, frame, paint: () => paint(), alive: () => live, setCamera: (next) => { camera = next; } };

  const paint = () => {
    const at = lit();

    paintChart(view, at, replay);
    paintBar(view, at, replay);
    paintDetails(view, at, opened);
  };

  host.replaceChildren(summary, credit, rules, frame, toggle, details, ...(delivery ? [delivery.node] : []));
  paint();

  // listener-owner: the host belongs to this block, which the Pad drops with it.
  host.addEventListener("visual-full", fullScreenResize(api, frame, () => camera));

  layOut(stage);

  return () => {
    live = false;
    settle();
    camera?.panZoom.destroy();
    actor.stop();
    delivery?.dispose();
  };
};
