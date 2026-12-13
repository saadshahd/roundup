import { createMemo, Errored, For, Loading, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { Element } from "@contracts/extension/Element";
import { copy } from "./copy";
import { loadLayout, type Layout, type LayoutGraph } from "../ui/graphLayout";

type Chart = Extract<Element, { kind: "statechart" }>;

const HEIGHT = 24;

/** The current state's label weight, as `.panel-chart-label[data-state="now"]` draws it. */
const NOW = 600;

const MARK = 14;

const OPTIONS = {
  elk: {
    "elk.edgeRouting": "ORTHOGONAL",
    "elk.spacing.nodeNode": "14",
    "elk.layered.spacing.nodeNodeBetweenLayers": "22",
    "elk.layered.considerModelOrder.strategy": "NODES_AND_EDGES",
  },
};

const widthOf = (text: string, font: string): number => {
  const context = document.createElement("canvas").getContext("2d");

  if (!context) return text.length * 6.5;

  context.font = font;

  return context.measureText(text).width || text.length * 6.5;
};

/** The size a font-size Token resolves to here, in px. */
const sizeOf = (token: string): string => {
  const probe = document.createElement("span");

  probe.style.fontSize = `var(${token})`;
  document.body.append(probe);

  const size = getComputedStyle(probe).fontSize || "12px";

  probe.remove();

  return size;
};

type Sized = { id: string; label: string; visits: number; mark: boolean; text: number; times: number; width: number; open: string | undefined };

/** U8083: each box is its label measured at its drawn weight plus 24, with 14 for the tick of a state passed and the measured `×N` plus 4 for a repeat. */
const sizesOf = (chart: Chart, family: string): Sized[] => {
  const label = sizeOf("--text-small");
  const count = sizeOf("--text-chart-count");

  return chart.states.map(state => {
    const mark = state.visits > 0 && state.id !== chart.current;
    const text = widthOf(state.label, `${state.id === chart.current ? NOW : 400} ${label} ${family}`);
    const times = state.visits > 1 ? widthOf(`×${state.visits}`, `${count} ${family}`) : 0;

    return { id: state.id, label: state.label, visits: state.visits, mark, text, times, width: Math.ceil(text + 24 + (mark ? MARK : 0) + (times > 0 ? times + 4 : 0)), open: state.open?.agent };
  });
};

/** The last height a chart took, so the area a Todo switch or a first layout leaves empty keeps the room the chart had. */
let kept = 0;

const family = (): string => getComputedStyle(document.body).fontFamily || "sans-serif";

const layoutOf = async (chart: Chart, sized: Sized[], load: () => Promise<LayoutGraph>): Promise<Layout> => {
  // read-guarded: `drawStatechart` shows `copy.chartFailed` when the layout fails.
  const layout = await load();

  const laid = await layout(
    sized.map(box => [box.id, { width: box.width, height: HEIGHT }]),
    chart.arrows.map(arrow => [`${arrow.from}>${arrow.to}`, arrow.from, arrow.to]),
    "DOWN",
    OPTIONS,
  );

  kept = laid.height;

  return laid;
};

const pathOf = (points: readonly { x: number; y: number }[]): string => points.map((point, index) => `${index === 0 ? "M" : "L"}${point.x} ${point.y}`).join(" ");

/** How a state draws: the current one, one the run passed, or one it has not reached. */
const stageOf = (id: string, mark: boolean, current: string | null | undefined): "now" | "past" | "later" => id === current ? "now" : mark ? "past" : "later";

const Drawn = (props: { chart: Chart; sized: Sized[]; layout: Layout; open: (agent: string) => void }) => {
  const at = (id: string) => props.layout.boxes[id] ?? { x: 0, y: 0 };
  const tone = () => props.chart.tone ?? "accent";

  return <svg class="panel-chart-drawing" role="group" aria-label={copy.chart} viewBox={`-2 -2 ${props.layout.width + 4} ${props.layout.height + 4}`} style={{ "max-width": `${props.layout.width + 4}px` }}>
    <defs>
      <marker id="panel-chart-head" class="panel-chart-head" data-taken="" viewBox="0 0 8 8" refX="7" refY="4" markerUnits="userSpaceOnUse" markerWidth="6" markerHeight="6" orient="auto"><path d="M0 0 L8 4 L0 8 Z" /></marker>
      <marker id="panel-chart-head-idle" class="panel-chart-head" viewBox="0 0 8 8" refX="7" refY="4" markerUnits="userSpaceOnUse" markerWidth="6" markerHeight="6" orient="auto"><path d="M0 0 L8 4 L0 8 Z" /></marker>
    </defs>
    <For each={props.chart.arrows}>{arrow => <path class="panel-chart-arrow" data-taken={arrow.taken ? "" : undefined} d={pathOf(props.layout.routes[`${arrow.from}>${arrow.to}`] ?? [])} marker-end={`url(#panel-chart-head${arrow.taken ? "" : "-idle"})`} />}</For>
    <For each={props.sized}>{box => {
      const state = () => stageOf(box.id, box.mark, props.chart.current);

      const body = <>
        <rect class="panel-chart-box" data-state={state()} data-tone={state() === "now" ? tone() : undefined} width={box.width} height={HEIGHT} rx={HEIGHT / 2} />
        <Show when={box.mark}><path class="panel-chart-tick" d="M12 12.5 L15 15.5 L20 9" /></Show>
        <text class="panel-chart-label" data-state={state()} x={12 + (box.mark ? MARK : 0)} y={HEIGHT / 2}>{box.label}</text>
        <Show when={box.times > 0}><text class="panel-chart-visits" x={12 + (box.mark ? MARK : 0) + box.text + 4} y={HEIGHT / 2}>{`×${box.visits}`}</text></Show>
      </>;

      return <g class="panel-chart-state" transform={`translate(${at(box.id).x} ${at(box.id).y})`}>
        {box.open ? <g class="panel-chart-open" role="button" tabindex="0" aria-label={box.label} aria-current={state() === "now" ? "step" : undefined} onClick={() => props.open(box.open ?? "")} onKeyDown={event => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); props.open(box.open ?? ""); } }}>{body}</g> : body}
      </g>;
    }}</For>
  </svg>;
};

type Shown = { chart: Chart; sized: Sized[]; layout: Layout };

/** The chart last drawn under each element id, kept while the next layout is made. */
const last = new Map<string, Shown>();

/** U8083: the Todo's kind as its whole statechart, top to bottom, drawn with the one `loadLayout` and lit along the path the run took; a click on a state that has an Agent opens that Agent's view. A redraw keeps the chart last drawn under the same id until the new layout is ready, and an id never drawn shows an empty area of the height the last chart took. */
export const drawStatechart = (id: string, chart: Chart, open: (agent: string) => void, load: () => Promise<LayoutGraph> = loadLayout): JSX.Element => {
  const laid = createMemo((): Shown | Promise<Shown> => {
    const build = (): Shown | Promise<Shown> => {
      const sized = sizesOf(chart, family());

      const shown = (layout: Layout): Shown => {

        const now = { chart, sized, layout };

        last.set(id, now);

        return now;
      };

      return layoutOf(chart, sized, load).then(shown);
    };

    // Labels are measured once the fonts they draw in have loaded, so no label leaves its box.
    return document.fonts === undefined || document.fonts.status === "loaded" ? build() : document.fonts.ready.then(build);
  });

  const pending = (): JSX.Element => {
    const before = last.get(id);

    return before ? <Drawn {...before} open={open} /> : <div class="panel-chart-pending" style={{ height: `${kept}px` }} />;
  };

  return <div class="panel-chart" style={{ "min-height": `${kept}px` }}>
    <Errored fallback={<p class="panel-meta">{copy.chartFailed}</p>}>
      <Loading fallback={pending()}>
        <Show when={laid()} keyed>{found => <Drawn {...found} open={open} />}</Show>
      </Loading>
    </Errored>
  </div>;
};
