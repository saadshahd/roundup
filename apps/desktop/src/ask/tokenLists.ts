import { createMemo, createSignal } from "solid-js";
import { segments, slashAt, tokenAt } from "../state/askTokens";
import type { SlashRow } from "../state/sessionCommands";

type Item = { value: string; label: string };

export const createTokenLists = (input: {
  text(): string;
  dismissed(): boolean;
  names(): readonly Item[];
  projects(): readonly { name: string }[];
  known(): readonly Item[];
  modes(): readonly Item[];
  slash?(): { from: number; rows: readonly SlashRow[] } | null;
}) => {
  const [caret, setCaret] = createSignal(0);
  const projectNames = () => input.projects().map(project => project.name);
  const workstreams = () => [...input.names(), ...input.known().filter(item => !input.names().some(seen => seen.value === item.value))];
  const modeRows = () => input.modes().filter(mode => !workstreams().some(each => each.label.toLowerCase() === mode.label.toLowerCase()));

  const typing = createMemo(() => {
    const slash = input.slash?.();

    return tokenAt(input.text(), caret()) ?? (slash ? slashAt(input.text(), caret(), slash.from) : null);
  });

  const matching = createMemo(() => {
    const token = typing();

    if (input.dismissed() || token === null) return [];
    const word = token.word.toLowerCase();
    const items: readonly (Item | SlashRow)[] = token.sigil === "/" ? input.slash?.()?.rows ?? [] : token.sigil === "#" ? projectNames().map(name => ({ value: name, label: name })) : [...workstreams(), ...modeRows()];

    return items.filter(item => item.label.toLowerCase().includes(word));
  });

  const tinted = createMemo(() => {
    const slash = input.slash?.();

    return segments(input.text(), projectNames(), workstreams().map(item => item.label), modeRows().map(item => item.label), slash ? { from: slash.from, names: slash.rows.map(row => row.value) } : undefined);
  });

  return { caret, setCaret, workstreams, modeRows, typing, matching, tinted };
};
