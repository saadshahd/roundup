import { makeEventListener } from "@solid-primitives/event-listener";
import { createEffect } from "solid-js";
import type { ConnectedProject } from "../state/connectedProject";
import type { SettingsViewState } from "../state/settingsView";

const RAIL_ROW = ".rail [role=treeitem]";

type Source = { project: () => string | null; connectionOf?: (path: string) => ConnectedProject | undefined; onOpenChange?: (open: boolean) => void; navigation?: () => string };

export const yieldToRail = (source: Source, view: SettingsViewState, reset: () => void) => {
  let walking = false;

  let project = source.project();

  createEffect(() => [source.project(), source.navigation?.()] as const, ([current]) => {
    reset();

    const switched = current !== project;

    project = current;

    if (!switched && view.open()) { source.onOpenChange?.(false); view.close(false); }
  }, { defer: true });
  makeEventListener(document, "keydown", press => {
    walking = view.open() && (press.key === "ArrowUp" || press.key === "ArrowDown") && !press.altKey && !press.metaKey && !press.ctrlKey && !press.shiftKey && press.target instanceof Element && press.target.closest(RAIL_ROW) !== null;
  }, { capture: true });
  makeEventListener(document, "focusin", focus => {
    const id = focus.target instanceof HTMLElement ? focus.target.closest<HTMLElement>(RAIL_ROW)?.dataset.id : undefined;

    if (!walking || !view.open() || id === undefined) return;
    walking = false;
    source.connectionOf?.(source.project() ?? "")?.rail.select(id);
  });
};
