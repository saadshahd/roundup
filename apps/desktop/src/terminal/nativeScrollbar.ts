import { showScrollbars } from "../scrollHover";
import type { ScrollPlace, ScrollRange } from "./emulator";

const MIN_THUMB_PX = 20;

export const createScrollbar = (): HTMLDivElement => {
  const thumb = document.createElement("div");

  thumb.className = "gpu-terminal-scrollbar";
  thumb.setAttribute("aria-hidden", "true");

  return thumb;
};

export const drawScrollbar = (
  { element, scrollbar, cellHeight }: { element: HTMLElement; scrollbar: HTMLElement; cellHeight: number },
  { visibleRows, totalRows }: ScrollRange,
  place: ScrollPlace | null,
  restored: boolean,
): void => {
  const hiddenRows = totalRows - visibleRows;

  element.toggleAttribute("data-scrollback", hiddenRows > 0);

  if (hiddenRows <= 0) return;

  const track = visibleRows * cellHeight;
  const length = Math.max(MIN_THUMB_PX, Math.floor(track * visibleRows / totalRows));
  const line = place?.line ?? hiddenRows;

  scrollbar.style.height = `${length}px`;
  scrollbar.style.top = `${Math.round(line * (track - length) / hiddenRows)}px`;

  if (!restored) showScrollbars(element);
};
