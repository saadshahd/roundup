import { debounce } from "@solid-primitives/scheduled";
import { createRoot, getOwner, runWithOwner } from "solid-js";
import { createXtermEmulators, type Emulator, type EmulatorFactory, type ViewRows } from "./emulator";

const IDLE_MS = 2000;

type Tenant = {
  copy(text: string): Promise<void>;
  input: Parameters<Emulator["onInput"]>[0];
  scrolled(): void;
  rows(rows: ViewRows): void;
  painted(): void;
};

const nobody: Tenant = { copy: async () => {}, input: () => {}, scrolled: () => {}, rows: () => {}, painted: () => {} };

const createSeat = (build: (copy: Tenant["copy"]) => Emulator) => {
  let tenant = nobody;
  let rows: ViewRows | null = null;
  const painter = build((text) => tenant.copy(text));

  painter.onInput((bytes, userInput) => tenant.input(bytes, userInput));
  painter.onScroll(() => tenant.scrolled());
  painter.onRows?.((next) => { rows = next; tenant.rows(next); });
  painter.onFrame?.(() => tenant.painted());

  return {
    painter,
    take: (id: string, copy: Tenant["copy"]): Emulator => {
      const taken = { ...nobody, copy };

      tenant = taken;
      painter.bind?.(id);

      return {
        ...painter,
        onInput: (listener) => { taken.input = listener; },
        onScroll: (listener) => { taken.scrolled = listener; },
        onRows: (listener) => {
          taken.rows = listener;

          if (rows) listener(rows);
        },
        onFrame: (listener) => { taken.painted = listener; },
      };
    },
    leave: (): void => {
      tenant = nobody;
      painter.onLink(() => {});
      painter.onResize?.(() => {});
      painter.vacate?.();
    },
  };
};

const reusePainters = (build: (copy: Tenant["copy"]) => Emulator): EmulatorFactory => {
  const idle: ReturnType<typeof createSeat>[] = [];

  const drop = debounce(() => {
    for (const seat of idle.splice(0)) seat.painter.dispose();
  }, IDLE_MS);

  return (id, copy = nobody.copy) => {
    const seat = idle.pop() ?? createSeat(build);
    const emulator = seat.take(id, copy);

    return {
      ...emulator,
      dispose: () => {
        seat.leave();
        idle.push(seat);
        drop();
      },
    };
  };
};

export const createViewEmulators = (...[probe, createWebgl]: Parameters<typeof createXtermEmulators>): EmulatorFactory => {
  const create = createXtermEmulators(probe, createWebgl, true);

  const scope = runWithOwner(null, () => createRoot(getOwner));

  return reusePainters((copy) => runWithOwner(scope, () => create("", copy)));
};
