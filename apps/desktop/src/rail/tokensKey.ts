import { LEADER } from "../keys/chords";

export const tokensKey = (
  rail: { selected: () => string | null; nodes: readonly { id: string; kind: string }[] },
  open: (id: string) => void,
) => ({
  action: LEADER["leader.tokens"],
  capture: () => {
    const id = rail.selected();

    return { available: () => !!id && rail.nodes.some(node => node.id === id && node.kind === "workstream"), invoke: () => { if (id) open(id); } };
  },
});
