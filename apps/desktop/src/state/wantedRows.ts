import { captureFocus } from "../keys/focus";
import type { RailNode } from "@contracts/agent/RailNode";

export const createWantedRows = (tree: () => readonly RailNode[], allPicks: () => number, select: (id: string | null, focus: ReturnType<typeof captureFocus>) => void, selected: () => string | null) => {
  let own = 0;
  const picks = () => allPicks() - own;
  let wanted: { id: string; since: number; focus: ReturnType<typeof captureFocus> }[] = [];

  const settle = (shown: readonly RailNode[] = tree()) => {
    const ready = wanted.filter(row => shown.some(node => node.id === row.id));

    if (ready.length === 0) return;
    wanted = wanted.filter(row => !ready.includes(row));

    for (const row of ready) if (picks() === row.since) select(row.id, row.focus);
  };

  const adding = () => {
    const since = picks();
    const focus = captureFocus(true);

    return (id: string) => {
      wanted.push({ id, since, focus });
      settle();
    };
  };

  const ends = new Map<string | null, string | null>();

  const drawn = (selecting: boolean, kind: RailNode["kind"], parent: string | null, id: string, draw: (id: string) => () => void) => {
    if (!selecting) return draw(id);
    const known = new Set(tree().map(node => node.id));
    const focus = captureFocus(true);
    const before = selected();
    const lift = draw(id);

    own++;
    select(id, focus);

    return () => {
      lift();

      if (selected() !== id) return;
      const landed = tree().find(node => !known.has(node.id) && node.kind === kind && node.parent === parent);
      const next = landed?.id ?? (ends.has(before) ? ends.get(before) ?? null : before);

      ends.set(id, next);
      own++;
      select(next, focus);
    };
  };

  return { settle, adding, drawn };
};
