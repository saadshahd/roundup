import { createEffect, createMemo, createSignal, flush } from "solid-js";
import { askedTodo, replaceToken } from "../state/askTokens";
import { createSessionCommands, todoSession, type SlashRow } from "../state/sessionCommands";
import type { ConnectedProject } from "../state/connectedProject";
import { createTokenLists } from "./tokenLists";

export { isSlashRow, SlashRowView } from "../ui/SlashRow";

export const createAskSlash = (connected: Pick<ConnectedProject, "app" | "rail">, text: () => string, builtinSource: string) => {
  const asked = createMemo(() => askedTodo(text()));
  const commands = createSessionCommands(connected, todoSession(connected, () => asked()?.todo ?? null), builtinSource);

  return (): { from: number; rows: readonly SlashRow[] } | null => {
    const found = asked();

    return found ? { from: found.from, rows: commands() } : null;
  };
};

export const createSlashField = (input: {
  text(): string;
  rows(): readonly SlashRow[] | null;
  field(): HTMLTextAreaElement | undefined;
  write(text: string, caret: number): void;
}) => {
  const [closed, setClosed] = createSignal(false);
  const [highlighted, setHighlighted] = createSignal<string | null>(null);

  const lists = createTokenLists({ text: input.text, dismissed: closed, names: () => [], projects: () => [], known: () => [], modes: () => [], slash: () => {
    const rows = input.rows();

    return rows ? { from: 0, rows } : null;
  } });


  createEffect(() => lists.matching(), list => { setHighlighted(previous => list.some(item => item.value === previous) ? previous : list[0]?.value ?? null); });

  const complete = (name: string) => {
    const token = lists.typing();
    const field = input.field();

    if (!token || !field) return;
    const written = replaceToken(input.text(), token, `/${name} `);

    input.write(written.text, written.caret);
    flush();
    field.focus({ preventScroll: true });
    field.setSelectionRange(written.caret, written.caret);
    lists.setCaret(written.caret);
  };

  const typed = (field: HTMLTextAreaElement) => {
    setClosed(false);
    lists.setCaret(field.selectionStart);
  };

  const escaped = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || lists.matching().length === 0) return false;
    event.preventDefault();
    event.stopPropagation();
    setClosed(true);

    return true;
  };

  return { escaped, items: lists.matching, word: () => lists.typing()?.word ?? "", highlighted, setHighlighted, complete, typed, caret: lists.setCaret, close: () => setClosed(true) };
};
