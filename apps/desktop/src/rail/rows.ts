import { modalOpen } from "../keys/registry";
import { strandedFocus } from "../keys/stranded";

export const ROW = '[role="treeitem"]';

export const ownKeys = { onKeyDown: (press: KeyboardEvent) => press.stopPropagation() };

export const focusedRowId = (press: KeyboardEvent): string | undefined =>
  press.target instanceof HTMLElement && press.target.matches(ROW) ? press.target.closest<HTMLElement>("[data-id]")?.dataset.id : undefined;

export const rowIdAt = (focus: Element | null, selected: string | null | undefined): string | undefined => focus instanceof HTMLElement && focus.matches(ROW) ? focus.closest<HTMLElement>("[data-id]")?.dataset.id
  : focus === document.body && !modalOpen() ? selected ?? undefined : undefined;

export const keyedRowIdAt = (press: KeyboardEvent, selected: string | null | undefined): string | undefined => focusedRowId(press) ?? (strandedRow(press) ? rowIdAt(document.body, selected) : undefined);

export const strandedRow = (press: KeyboardEvent): boolean => strandedFocus(press) && !press.repeat && railClicked();

let lastClickInRail = false;

export const railClicked = (): boolean => lastClickInRail;

export const forgetClick = (): void => { lastClickInRail = false; };

export const noteClick = (click: MouseEvent): void => { lastClickInRail = click.target instanceof Element && click.target.closest(ROW) !== null && click.target.closest(".rail-tree") !== null; };

export type RowActions = {
  folder: () => void;
  editor: () => void;
} & (
  | { kind: "workstream"; restart?: { pending: boolean; run: () => void; menu: (click: MouseEvent) => void } }
  | { kind: "group" }
  | { kind: "agent"; restart?: { pending: boolean; run: () => void; menu: (click: MouseEvent) => void }; stop?: () => void; ci?: boolean; play?: () => void }
);

export const keptMarks = (rows: readonly { id: string; parent: string | null }[], marked: (id: string) => boolean) => {
  const parents = new Map(rows.map(row => [row.id, row.parent]));
  const columns = new Set(rows.flatMap(row => (marked(row.id) ? [row.parent] : [])));

  return (id: string) => columns.has(parents.get(id) ?? null);
};
