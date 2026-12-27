import { createEffect, type Accessor } from "solid-js";

export const createWindowAttribute = (name: string, element: Accessor<HTMLElement | undefined>, value: Accessor<string | null>): void =>
  createEffect(() => [element(), value()] as const, ([host, current]) => {
    const window = host?.closest<HTMLElement>(".window");

    if (!window || current === null) return undefined;

    window.setAttribute(name, current);

    return () => window.removeAttribute(name);
  });
