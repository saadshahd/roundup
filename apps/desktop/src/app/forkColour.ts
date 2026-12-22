import type { AppSeam } from "./seam";

export const applyForkColour = async (app: Pick<AppSeam, "forkColour">, root: HTMLElement): Promise<void> => {
  const colour = await app.forkColour().catch(() => null);

  if (colour) root.dataset.forkColour = colour;
  else delete root.dataset.forkColour;
};
