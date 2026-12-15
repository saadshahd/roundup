import { createSignal, type Accessor } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";

export type BoardRow = {
  home: Accessor<string | null>;
  open(home: string): void;
  toggle(home: string): void;
  close(): void;
};

export const createBoardRow = (nodes: () => readonly RailNode[]): BoardRow => {
  const [chosen, setChosen] = createSignal<string | null>(null);

  const home = () => {
    const id = chosen();

    return id !== null && nodes().some(node => node.id === id && node.kind === "workstream") ? id : null;
  };

  return {
    home,
    open: id => setChosen(id),
    toggle: id => setChosen(current => current === id ? null : id),
    close: () => setChosen(null),
  };
};
