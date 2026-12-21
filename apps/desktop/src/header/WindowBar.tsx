import { plainFailure } from "../app/refusalCopy";
import { createEffect, createMemo, onCleanup, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import type { App } from "../app/seam";
import type { RailState } from "../state/rail";
import { resolvedWorkstream } from "../state/railTopology";
import { copy } from "./copy";

/** U449–U451: the Project strip and selected Workstream share the native window bar. */
export const WindowBar = (props: {
  app: Pick<App, "setWindowTitle" | "dragWindow" | "zoomWindow">;
  project: string | undefined;
  rail: RailState | undefined;
  children: JSX.Element;
  shelf?: JSX.Element;
  next?: JSX.Element;
  notice?: JSX.Element;
  covered?: boolean;
  onFailure: (message: string | null) => void;
}) => {
  const title = createMemo(() => {
    if (!props.project) return copy.roundup;

    const nodes = props.rail?.nodes ?? [];
    const id = resolvedWorkstream(nodes, props.rail?.selected() ?? null);
    const row = nodes.find((node) => node.id === id);

    if (row) return `${props.project} — ${row.name}`;

    return props.project;
  });

  let writing = false;
  let written: string | undefined;
  let disposed = false;

  onCleanup(() => { disposed = true; });

  // Serialize native writes: an older pending setter must finish before the newest title reaches the window.
  const write = async () => {
    if (writing || disposed) return;
    writing = true;

    while (!disposed && written !== untrack(title)) {
      const next = untrack(title);
      written = next;

      try {
        await props.app.setWindowTitle(next);

        if (!disposed) props.onFailure(null);
      } catch (error) {
        if (!(error instanceof Error)) throw error;

        if (!disposed) props.onFailure(plainFailure(error));
      }
    }

    writing = false;
  };

  createEffect(title, () => { void write(); });

  const empty = (target: EventTarget | null) => target instanceof Element && !target.closest('button, input, [role="tab"], [role="tablist"], [role="dialog"], [role="alertdialog"], [role="menu"], .traffic-lights');

  const action = async (kind: "drag" | "zoom") => {
    try {
      await (kind === "drag" ? props.app.dragWindow() : props.app.zoomWindow());
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      if (!disposed) props.onFailure(plainFailure(error));
    }
  };

  return (
    <div class="window-bar" data-flat-bar="" onMouseDown={(event) => {
      if (event.button === 0 && empty(event.target)) void action(event.detail === 2 ? "zoom" : "drag");
    }}>
      <div class="traffic-lights" aria-hidden="true" />
      <div style={{ display: "contents" }} inert={props.covered || undefined}>
        {props.children}
        {props.shelf}
      </div>
      <div class="notice-slot">{props.notice}</div>
      <div class="next-slot" inert={props.covered || undefined}>{props.next}</div>
    </div>
  );
};
