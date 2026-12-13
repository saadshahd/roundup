import { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";

type Size = { cols: number; rows: number };

export const createCropFit = (terminal: Terminal, element: HTMLElement) => {
  const addon = new FitAddon();
  let crop: Size = { cols: 0, rows: 0 };

  const place = (): void => {
    element.toggleAttribute("data-crop", crop.cols > 0 || crop.rows > 0);
    element.style.setProperty("--crop-cols", String(crop.cols));
    element.style.setProperty("--crop-rows", String(crop.rows));
    element.style.setProperty("--grid-cols", String(terminal.cols));
    element.style.setProperty("--grid-rows", String(terminal.rows));
  };

  const propose = (): Size | undefined => {
    const proposed = addon.proposeDimensions();

    return (
      proposed && {
        cols: proposed.cols + crop.cols,
        rows: proposed.rows + crop.rows,
      }
    );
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
    setCrop: (next: Size): void => {
      crop = next;
      place();
    },
  };
};
