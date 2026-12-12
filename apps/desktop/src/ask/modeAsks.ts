import { createEffect, createMemo, flush, createSignal, type Accessor } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import type { AppSeam } from "../app/seam";
import { dirOf, type Panels } from "../state/panels";

/** U8072a: each loaded Extension's Mode that the Daemon grants `asks`; the grants are read each time the bar opens. */
export const createModeList = (connected: { app: Pick<AppSeam, "rpc">; rail: { nodes: readonly RailNode[] } }, over: Accessor<boolean>) => {
  const [granted, setGranted] = createSignal<readonly string[]>([]);

  createEffect(createMemo(over), open => {
    if (open) void connected.app.rpc("extension.capabilities", null).then(listed => setGranted(listed.filter(each => each.granted.includes("asks")).map(each => each.dir)), () => undefined);
  });

  return createMemo(() => connected.rail.nodes.flatMap(node => node.kind === "extension" && granted().includes(dirOf(node.id)) ? [{ value: node.id, label: node.name }] : []));
};

type Selection = { start: number; end: number; direction: "none" };

/** EP20: a panel's ask button puts `prefix` at the start of the bar's text, keeping a draft, and the caret after it. */
const watchAsks = (asking: Accessor<{ mode: string; item: string } | null>, spend: () => void, bar: {
  open: () => void;
  text: () => string;
  setText: (value: string) => void;
  current: () => { revision: string } | undefined;
  drafts: { setSelection: (revision: string, selection: Selection) => void };
  field: () => HTMLTextAreaElement | undefined;
  setCaret: (at: number) => void;
}): void => createEffect(asking, request => {
  if (!request) return;
  spend();
  const prefix = `@${request.mode} #${request.item} `;

  bar.open();

  if (!bar.text().startsWith(prefix)) bar.setText(prefix + bar.text());

  // The edit and the field settle after the press's effect; the caret goes in once they have.
  queueMicrotask(() => {
    flush();
    const draft = bar.current();

    if (draft) void bar.drafts.setSelection(draft.revision, { start: prefix.length, end: prefix.length, direction: "none" });
    flush();
    const field = bar.field();

    if (field?.isConnected) {
      field.focus({ preventScroll: true });
      field.setSelectionRange(prefix.length, prefix.length);
      bar.setCaret(prefix.length);
    }
  });
});

/** EP20: what a panel's ask button puts in the Ask bar. Each request applies once: opening the bar later never replays it. */
export const watchPanelAsks = (panels: Pick<Panels, "asking" | "spendAsk">, bar: Parameters<typeof watchAsks>[2]): void => {
  watchAsks(panels.asking, panels.spendAsk, bar);
};
