import { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";

export type Size = { cols: number; rows: number };

export const createCropFit = (terminal: Terminal, element: HTMLElement) => {
  const addon = new FitAddon();
  let crop: Size = { cols: 0, rows: 0 };

  const place = (): void => {
    const cropped = crop.cols > 0 || crop.rows > 0;

    element.toggleAttribute("data-crop", cropped);

    if (cropped) {
      element.style.setProperty("--crop-cols", String(crop.cols));
      element.style.setProperty("--crop-rows", String(crop.rows));
      element.style.setProperty("--grid-cols", String(terminal.cols));
      element.style.setProperty("--grid-rows", String(terminal.rows));
    } else {
      element.style.removeProperty("--crop-cols");
      element.style.removeProperty("--crop-rows");
      element.style.removeProperty("--grid-cols");
      element.style.removeProperty("--grid-rows");
    }
  };

  const propose = (): Size | undefined => {
    const proposed = addon.proposeDimensions();

    return proposed && { cols: proposed.cols + crop.cols, rows: proposed.rows + crop.rows };
  };

  terminal.loadAddon(addon);
  terminal.onResize(place);

  return {
    propose,
    crop: () => `${crop.cols}x${crop.rows}`,
    fit: (): void => {
      const grid = propose();

      if (crop.cols === 0 && crop.rows === 0) addon.fit();
      else if (grid && (grid.cols !== terminal.cols || grid.rows !== terminal.rows)) terminal.resize(grid.cols, grid.rows);
    },
    setCrop: (next: Size): void => {
      crop = next;
      place();
    },
  };
};
