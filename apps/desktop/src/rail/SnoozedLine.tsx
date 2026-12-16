import { createEffect, Show, untrack } from "solid-js";
import { animate } from "motion";
import { useConnectedProject } from "../state/connectedProject";
import { durationMs } from "../ui/reorderMotion";
import { copy } from "./copy";
import type { RailNode } from "@contracts/agent/RailNode";
import { snoozedUntilOf, snoozedUntilText } from "./snooze";
import "./snooze.css";

const createSnoozeReturnPulse = (snoozedAt: () => number | null, asking: () => boolean, row: () => HTMLElement | undefined) => {
  const connected = useConnectedProject();
  let wasSnoozed = untrack(() => snoozedAt() !== null);

  createEffect(() => [snoozedAt() !== null, asking(), connected.reducedMotion()] as const, ([snoozed, asks, reduced]) => {
    const returned = wasSnoozed && !snoozed && asks && !reduced;

    wasSnoozed = snoozed;

    const glyph = returned ? row()?.querySelector<HTMLElement>(".glyph") : null;
    const seconds = glyph ? durationMs("--duration-return") / 1000 : 0;

    if (!glyph || !(seconds > 0)) return;

    const pulse = animate(glyph, { transform: ["scale(1)", "scale(1.25)", "scale(1)"] }, { duration: seconds });

    return () => pulse.cancel();
  });
};

export const SnoozedLine = (props: { node: RailNode; asking: boolean; row: () => HTMLElement | undefined }) => {
  const snoozedAt = () => snoozedUntilOf(props.node, Date.now());

  createSnoozeReturnPulse(snoozedAt, () => props.asking, untrack(() => props.row));

  return <Show when={snoozedAt()}>{until => <p class="snoozed-until">{copy.snoozedUntil(snoozedUntilText(until(), Date.now()))}</p>}</Show>;
};
