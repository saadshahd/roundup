export type Snapshot = { field: string | undefined; start: number | null; end: number | null; scrolls: ReadonlyArray<readonly [string, number]>; top: number };

const fieldIn = (section: HTMLElement, id: string): HTMLElement | null => section.querySelector<HTMLElement>(`[data-field="${CSS.escape(id)}"]`);

export const snapshot = (section: HTMLElement | undefined): Snapshot => {
  const field = document.activeElement instanceof HTMLElement ? document.activeElement.closest<HTMLElement>("[data-field]") : null;
  const area = field instanceof HTMLTextAreaElement ? field : null;

  return {
    field: field?.dataset["field"],
    start: area?.selectionStart ?? null,
    end: area?.selectionEnd ?? null,
    scrolls: [...section?.querySelectorAll<HTMLElement>("[data-field]") ?? []].map(each => [each.dataset["field"] ?? "", each.scrollTop] as const),
    top: section?.scrollTop ?? 0,
  };
};

export const restore = (section: HTMLElement | undefined, before: Snapshot, kept: boolean): void => {
  if (!section) return;

  section.scrollTop = before.top;

  for (const [field, top] of before.scrolls) {
    const each = fieldIn(section, field);

    if (each) each.scrollTop = top;
  }

  const again = before.field === undefined ? null : fieldIn(section, before.field);

  if (again && kept) {
    again.focus({ preventScroll: true });

    if (again instanceof HTMLTextAreaElement && before.start !== null && before.end !== null) again.setSelectionRange(before.start, before.end);
  } else if (kept && !section.contains(document.activeElement)) section.focus({ preventScroll: true });
};
