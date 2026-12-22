import { onCleanup } from "solid-js";
import type { Accessor } from "solid-js";
import { createRestartable } from "../ink/restartable";
import type { ConnectedProject } from "../state/connectedProject";
import type { Screens } from "./screens";

export const createFileDrop = (
  connected: Pick<ConnectedProject, "app" | "daemonExit">,
  screens: () => Pick<Screens, "emulatorFor" | "exited" | "pasteDropped">,
  terminal: () => string | null,
  body: () => HTMLElement | undefined,
): Accessor<boolean> => {
  const takes = (): string | null => {
    const id = terminal();

    return id !== null && connected.daemonExit() === null && !screens().exited(id) ? id : null;
  };

  const [over, setOver] = createRestartable(takes, false);

  const inBody = (x: number, y: number): boolean => {
    const view = body();
    const box = view?.getBoundingClientRect();

    if (view === undefined || box === undefined || x < box.left || x >= box.right || y < box.top || y >= box.bottom) return false;

    // An open Drawer or another view sits over this one, so the rectangle alone would take its drops.
    const hit = document.elementFromPoint?.(x, y);

    return hit === undefined || (hit !== null && view.contains(hit));
  };

  onCleanup(connected.app.onFileDrop((drop) => {
    const id = takes();

    if (drop.phase === "leave" || id === null || !inBody(drop.x, drop.y)) {
      setOver(false);

      return;
    }

    setOver(drop.phase === "over");

    if (drop.phase === "drop") {
      screens().emulatorFor(id).focus();
      screens().pasteDropped(id, drop.paths);
    }
  }));

  return over;
};
