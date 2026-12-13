import type { ProjectMap as ProjectMapRead } from "@contracts/project/ProjectMap";
import { createMemo, createSignal, flush, For, onCleanup, onSettled, Show } from "solid-js";
import { createEventListener } from "@solid-primitives/event-listener";
import { createOpenAt } from "../changes/editor";
import { failureOf } from "../app/failureOf";
import { Icon } from "../ink/Icon";
import { CHORDS } from "../keys/chords";
import { activationSource, modalOpen, registerKeys, type ActivationSource } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import { SegmentGroup } from "../ui/SegmentGroup";
import { Tip } from "../ui/Tip";
import { easingOutCurve } from "../ui/reorderMotion";
import { copy } from "./copy";
import { Describe } from "./DescribeButton";
import { type Item, itemsOf, kindsOf, layoutOf, type Metric, type Tile, treeOf } from "./tree";
import { fadeHandles, type Handle, type Rect, resizeLevel, type Size, zoomHandles } from "./motion";

/** One level in view: the crumb it carries, the items it holds before they are sized, and where its tile lay in the level above. */
type Level = { label: string; source: Item[]; from: Rect | null };

type Roots = { folders: Item[]; kinds: Item[] | null; read: ProjectMapRead | null };

type Lens = "folders" | "kinds";

const METRICS = (["lines", "files"] as const).map(value => ({ value, label: copy.metrics[value] }));

const LENSES = (["folders", "kinds"] as const).map(value => ({ value, label: copy.lenses[value] }));

const Layer = (props: { tiles: Tile[]; metric: Metric; inert: boolean; onMount: (element: HTMLElement) => void; onRelease: () => void; onOpen: (tile: Tile, source: ActivationSource) => void }) => {
  onCleanup(() => props.onRelease());

  const placed = createMemo(() => new Map(props.tiles.map(tile => [tile.item, tile])));

  return <div class="map-level" inert={props.inert} ref={props.onMount}>
    <For each={[...placed().values()]} keyed={tile => tile.item.kind === "smaller" ? "smaller" : tile.item}>{at => <TileButton tile={at()} metric={props.metric} onOpen={props.onOpen} />}</For>
  </div>;
};

const Totals = (props: { items: Item[] }) => {
  const sum = createMemo(() => props.items.reduce((total, item) => ({ lines: total.lines + item.lines, files: total.files + item.files }), { lines: 0, files: 0 }));

  return <span class="map-totals"><span>{copy.lines(sum().lines)}</span><span class="map-totals-files">{copy.files(sum().files)}</span></span>;
};

const Crumbs = (props: { trail: Level[]; onZoomOut: (to: number, source: ActivationSource) => void }) => (
  <nav class="map-crumbs" aria-label={copy.crumbs}>
    <For each={props.trail}>{(each, at) => <>
      <Show when={at() > 0}><span class="map-crumb-divider" aria-hidden="true">/</span></Show>
      <Show when={at() < props.trail.length - 1} fallback={<span class="map-crumb" aria-current="location">{each.label}</span>}>
        <button type="button" class="map-crumb" data-button="quiet" onClick={event => props.onZoomOut(at(), activationSource(event))}>{each.label}</button>
      </Show>
    </>}</For>
  </nav>
);

const Switches = (props: { metric: Metric; lens: Lens; onMetric: (next: Metric) => void; onLens: (next: Lens) => void; onSource: (source: ActivationSource) => void }) => {
  const [root, setRoot] = createSignal<HTMLElement>();

  // Captured, so the source is known before the radio's own handler changes the value.
  createEventListener(root, "keydown", () => props.onSource("key"), true);
  createEventListener(root, "pointerdown", () => props.onSource("pointer"), true);
  createEventListener(root, "click", event => props.onSource(activationSource(event)), true);

  return (
  <div class="map-switches" ref={setRoot}>
    <SegmentGroup label={copy.switches.metric} segments={METRICS} value={props.metric} onValueChange={props.onMetric} />
    <SegmentGroup label={copy.switches.lens} segments={LENSES} value={props.lens} onValueChange={props.onLens} />
  </div>
  );
};

const TileButton = (props: { tile: Tile; metric: Metric; onOpen: (tile: Tile, source: ActivationSource) => void }) => (
  <Tip kind="changing" text={`${props.tile.item.label} · ${props.metric === "lines" ? copy.lines(props.tile.item.lines) : copy.files(props.tile.item.files)}`}>{trigger =>
    <button {...trigger()} type="button" class="map-tile" data-kind={props.tile.item.kind}
      style={{ left: `${props.tile.x}px`, top: `${props.tile.y}px`, width: `calc(${props.tile.width}px - var(--space-1))`, height: `calc(${props.tile.height}px - var(--space-1))` }}
      onClick={event => { event.stopPropagation(); props.onOpen(props.tile, activationSource(event)); }}>
      <span class="map-tile-ground" />
      <span class="map-tile-head"><Show when={props.tile.item.kind !== "filekind"}><Icon name={props.tile.item.kind === "file" ? "file" : "folder"} /></Show><span class="map-tile-name">{props.tile.item.label}</span></span>
      <Show when={props.tile.item.description !== null && props.tile.height >= 100 && props.tile.width >= 160}><span class="map-tile-description">{props.tile.item.description}</span></Show>
    </button>}</Tip>
);

/** The centre view of the Project's folders as a zooming treemap (PM2a–PM2f). */
export const ProjectMap = () => {
  const connected = useConnectedProject();
  const { app, project, hideView, reducedMotion } = connected;
  const open = createOpenAt(app, () => project.path, () => []);

  const [trail, setTrail] = createSignal<Level[]>([]);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [metric, setMetric] = createSignal<Metric>("lines");
  const [lens, setLens] = createSignal<Lens>("folders");
  const [size, setSize] = createSignal<Size>({ width: 0, height: 0 });
  const [leaving, setLeaving] = createSignal<Level | null>(null);
  const layers = new Map<Level, HTMLElement>();
  let running: Handle[] = [];
  let roots: Roots = { folders: [], kinds: null, read: null };
  let how: ActivationSource = "pointer";
  let stage!: HTMLDivElement;
  let region: HTMLElement | undefined;

  const level = () => trail().at(-1);

  const shown = () => {
    const old = leaving();
    const now = level();

    if (!now) return [];

    return old ? [old, now] : [now];
  };

  const tiles = (each: Level) => layoutOf(itemsOf(each.source, metric()), size().width, size().height, metric());

  let unfocused = false;

  const focusFirst = () => {
    const now = level();
    const layer = now ? layers.get(now) : undefined;
    const first = layer?.querySelector<HTMLElement>(".map-tile");

    unfocused = !first;
    first?.focus({ preventScroll: true });
  };

  const measure = () => {
    const style = getComputedStyle(stage);
    const px = (value: string) => Number.parseFloat(value) || 0;

    setSize({ width: stage.clientWidth - px(style.paddingLeft) - px(style.paddingRight), height: stage.clientHeight - px(style.paddingBottom) });

    if (unfocused) {
      flush();
      focusFirst();
    }
  };

  const finish = () => {
    const handles = running;

    running = [];

    for (const handle of handles) handle.complete();
    setLeaving(null);
  };

  const change = (next: Level[], play: ((from: HTMLElement, to: HTMLElement) => Handle[]) | null, source: ActivationSource, refocus = true) => {
    finish();
    const old = level();

    setTrail(next);

    if (source === "pointer" && old && play) {
      setLeaving(old);
      flush();
      const from = layers.get(old);
      const now = level();
      const to = now ? layers.get(now) : undefined;

      if (from && to) {
        const handles = play(from, to);

        running = handles;
        const mine = handles;

        void Promise.all(handles.map(handle => handle.finished)).then(() => { if (running === mine) { running = []; setLeaving(null); } });
      } else setLeaving(null);
    } else flush();

    if (refocus) focusFirst();
  };

  const playZoom = (rect: Rect | null, direction: "in" | "out") => {
    if (!rect) return null;
    const initialSize = size();
    const initialEase = easingOutCurve();
    const initialReduced = reducedMotion();

    return (from: HTMLElement, to: HTMLElement) => zoomHandles(from, to, rect, direction, initialSize, initialEase, initialReduced);
  };

  const zoomIn = (tile: Tile, source: ActivationSource) => {
    const { item } = tile;

    if (item.kind === "file") {
      open(item.path);

      return;
    }

    change([...trail(), { label: item.name, source: item.children, from: { x: tile.x, y: tile.y, width: tile.width, height: tile.height } }], playZoom(tile, "in"), source);
  };

  const zoomOut = (to: number, source: ActivationSource) => {
    const path = trail();
    const gone = path[to + 1];

    if (!gone) return;
    change(path.slice(0, to + 1), playZoom(gone.from, "out"), source);
  };

  const rootOf = (next: Lens): Level => {
    if (next === "kinds") roots.kinds ??= roots.read ? kindsOf(roots.read) : [];

    return { label: project.name, source: next === "kinds" ? roots.kinds ?? [] : roots.folders, from: null };
  };

  const chooseLens = (next: Lens) => {
    if (next === lens() || !roots.read) return;
    setLens(next);
    change([rootOf(next)], (from, to) => fadeHandles(from, to, reducedMotion()), how, false);
  };

  const chooseMetric = (next: Metric) => {
    if (next === metric()) return;
    const now = level();
    const layer = now ? layers.get(now) : undefined;

    if (how !== "pointer" || !layer) {
      setMetric(next);
      flush();

      return;
    }

    void resizeLevel(layer, reducedMotion(), () => { setMetric(next); flush(); });
  };

  const up = (source: ActivationSource) => {
    if (trail().length > 1) zoomOut(trail().length - 2, source);
    else hideView("map", source);
  };

  registerKeys({ kind: "region", element: () => region }, [{ chords: ["Escape"], run: event => { event.preventDefault(); up("key"); } }]);

  onSettled(() => {
    measure();
    const observer = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(measure);

    observer?.observe(stage);

    void (async () => {
      const failed = await failureOf(async () => {
        const read = await app.rpc("project.map", null);

        roots = { folders: treeOf(read, read.files).children, kinds: null, read };
        setTrail([rootOf("folders")]);
      });

      setFailure(failed);
      measure();
      queueMicrotask(() => { flush(); focusFirst(); });
    })();

    return () => observer?.disconnect();
  });
  onCleanup(() => { for (const handle of running) handle.complete(); });

  return (
    <section class="map" aria-label={copy.map} ref={element => { region = element; }}>
      <header class="map-header">
        <Crumbs trail={trail()} onZoomOut={zoomOut} />
        <Switches metric={metric()} lens={lens()} onMetric={chooseMetric} onLens={chooseLens} onSource={source => { how = source; }} />
        <Totals items={level()?.source ?? []} />
        <Show when={lens() === "folders" && level()}>{now => <Describe app={app} cwd={project.path} project={project.name} tiles={() => tiles(now())} />}</Show>
        <button type="button" class="map-close" data-button="quiet" onClick={() => hideView("map")}>{copy.close}</button>
      </header>
      <div class="map-stage" ref={stage} onClick={event => {
        const background = event.target === event.currentTarget || (event.target instanceof HTMLElement && event.target.classList.contains("map-level"));

        if (background && trail().length > 1) zoomOut(trail().length - 2, activationSource(event));
      }}>
        <Show when={failure()}>{error => <p class="map-note" role="status">{copy.readFailed(error())}</p>}</Show>
        <Show when={failure() === null && trail().length === 0}><p class="map-note">{copy.reading}</p></Show>
        <For each={shown()}>{each => <Layer tiles={tiles(each)} metric={metric()} inert={each === leaving()} onMount={element => { layers.set(each, element); }} onRelease={() => layers.delete(each)} onOpen={zoomIn} />}</For>
      </div>
    </section>
  );
};
