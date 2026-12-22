import { railAtStart, railSliding } from "../rail/sliding";
import { drawerSliding } from "../drawer/sliding";
import { shelfSliding } from "../shelf/sliding";
import { resizeDragging } from "./dragging";

export const layoutMoving = (): boolean => resizeDragging() || drawerSliding() || shelfSliding() || railSliding() && !railAtStart();

const nextFrame = () => new Promise(resolve => requestAnimationFrame(resolve));

export const layoutRested = async () => {
  await new Promise(resolve => setTimeout(resolve));

  while (layoutMoving()) await nextFrame();
};
