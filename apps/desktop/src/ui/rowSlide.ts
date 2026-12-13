import { type FoldEngine, motion } from "./fold";
import { durationMs, easingOutCurve } from "./reorderMotion";

const tag = "data-layout";

export const slideRow = async (options: { scope: Element; rows: string; moved: () => Element | null | undefined; update: () => Promise<void>; reduced: boolean; engine?: FoldEngine }) => {
  const { scope, rows, update, reduced, engine = motion } = options;
  const root = scope.ownerDocument.documentElement;

  if (reduced) {
    await update();
    const row = options.moved();

    if (row) engine.animate(row, { opacity: [0, 1] }, { duration: durationMs("--duration-reduced", root) / 1000 });

    return;
  }

  const projected = [...scope.querySelectorAll(rows)];

  for (const row of projected) row.setAttribute(tag, "position");
  const group = await engine.animateLayout(scope, update, { duration: durationMs("--duration-layout", root) / 1000, ease: easingOutCurve(root) });

  await group.finished.finally(() => { for (const row of scope.querySelectorAll(rows)) row.removeAttribute(tag); });
};
