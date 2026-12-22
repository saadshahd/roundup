import { lazy, untrack, type Component } from "solid-js";
import { logFailure } from "./log";
import { copy } from "./copy";

type Chunk = { load: () => Promise<Component<any>>; component: Component<any> | null; started: Promise<void> | null; imports: number };

const chunks = new Map<string, Chunk>();

let idled = false;

const start = (chunk: Chunk) => chunk.started ??= (chunk.imports++, chunk.load()).then(component => { chunk.component = component; }, () => { chunk.started = null; });

export const lazyOnIdle = <P extends Record<string, any>>(key: string, load: () => Promise<Component<P>>): Component<P> => {
  const chunk: Chunk = chunks.get(key) ?? { load, component: null, started: null, imports: 0 };

  const makePending = () => lazy(async () => {
    await start(chunk);

    try {
      return { default: chunk.component ?? await load() };
    } catch (error) {
      pending = makePending();
      throw error;
    }
  });

  let pending = makePending();

  chunks.set(key, chunk);

  if (idled) void start(chunk);

  return props => {
    const ready = chunk.component;

    return ready ? untrack(() => ready(props)) : pending(props);
  };
};

export const whenIdle = (run: () => void): void => void ("requestIdleCallback" in window ? requestIdleCallback(run) : setTimeout(run, 200));

export const loadChunksOnIdle = (idle: (run: () => void) => void = whenIdle): void =>
  idle(() => {
    idled = true;

    for (const chunk of chunks.values()) void start(chunk);
  });

export const chunkImports = (): Record<string, number> => Object.fromEntries([...chunks].map(([key, chunk]) => [key, chunk.imports]));

export const loadScrollbars = (idle: (run: () => void) => void = whenIdle, load: () => Promise<{ trackScrollbars: (root: Document) => void }> = () => import("../scrollHover")): void =>
  idle(() => void load().then(({ trackScrollbars }) => trackScrollbars(document)).catch(error => {
    document.documentElement.setAttribute("data-scrollbars", "");
    logFailure(copy.scrollbarsLoadLog, error);
  }));
