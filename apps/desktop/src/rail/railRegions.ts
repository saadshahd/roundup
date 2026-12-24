import { createMemo, createSignal } from "solid-js";
import { sameList } from "./railTree";

const present = (elements: readonly (HTMLElement | undefined)[]): readonly HTMLElement[] => elements.filter((element): element is HTMLElement => element !== undefined);

export const createRailRegions = () => {
  const [container, setContainer] = createSignal<HTMLElement>();
  const [modesMount, setModesMount] = createSignal<HTMLElement>();
  const [laterMount, setLaterMount] = createSignal<HTMLElement>();
  const docks = createMemo(() => present([modesMount(), laterMount()]), { equals: sameList });
  const regions = createMemo(() => present([container(), ...docks()]), { equals: sameList });

  return { container, setContainer, modesMount, setModesMount, laterMount, setLaterMount, docks, regions };
};
