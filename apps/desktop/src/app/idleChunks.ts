import { lazy, untrack, type Component } from "solid-js";

type Chunk = { load: () => Promise<Component<any>>; component: Component<any> | null; started: Promise<void> | null; imports: number };

const chunks = new Map<string, Chunk>();

let idled = false;

const start = (chunk: Chunk) => chunk.started ??= (chunk.imports++, chunk.load()).then(component => { chunk.component = component; }, () => { chunk.started = null; });

/** R8935b: a surface's chunk is fetched once, on idle, by key; once it is in, a first open mounts it in place with no Loading frame. */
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

/** Runs `run` once the webview goes idle; WebKit without `requestIdleCallback` waits 200 ms. */
export const whenIdle = (run: () => void): void => void ("requestIdleCallback" in window ? requestIdleCallback(run) : setTimeout(run, 200));

/** R8935b: after the first paint, when the webview goes idle, loads every registered chunk once; a later call loads none. */
export const loadChunksOnIdle = (idle: (run: () => void) => void = whenIdle): void =>
  idle(() => {
    idled = true;

    for (const chunk of chunks.values()) void start(chunk);
  });

/** How many times each registered chunk has been imported. */
export const chunkImports = (): Record<string, number> => Object.fromEntries([...chunks].map(([key, chunk]) => [key, chunk.imports]));
