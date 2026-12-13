import { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";

type Size = { cols: number; rows: number };

/**
 * xterm's FitAddon for a Terminal whose program leaves `crop` blank columns and rows at the left and top: the grid it
 * proposes and fits grows by the crop, and `--crop-*` and `--grid-*` on `element` let the stylesheet shift the screen
 * by that many cells. With no crop the addon itself fits, so a fit that changes nothing resizes nothing and truncates
 * no screen a program drew.
 */
export const createCropFit = (terminal: Terminal, element: HTMLElement) => {
  const addon = new FitAddon();
  let crop: Size = { cols: 0, rows: 0 };

  const place = (): void => {
    element.style.setProperty("--crop-cols", String(crop.cols));
    element.style.setProperty("--crop-rows", String(crop.rows));
    element.style.setProperty("--grid-cols", String(terminal.cols));
    element.style.setProperty("--grid-rows", String(terminal.rows));
  };

  const propose = (): Size | undefined => {
    const proposed = addon.proposeDimensions();

    return proposed && { cols: proposed.cols + crop.cols, rows: proposed.rows + crop.rows };
  };

  terminal.loadAddon(addon);
  terminal.onResize(place);

  return {
    propose,
    fit: (): void => {
      const grid = propose();

      if (crop.cols === 0 && crop.rows === 0) addon.fit();
      else if (grid) terminal.resize(grid.cols, grid.rows);
    },
    /** Sets the crop; the next `fit` applies it. */
    setCrop: (next: Size): void => {
      crop = next;
      place();
    },
  };
};
