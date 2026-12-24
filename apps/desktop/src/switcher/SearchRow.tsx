import { Show } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { shownKind } from "../ink/FailureLine";
import { Icon, type IconName } from "../ink/Icon";
import { KindGlyph } from "../ink/KindGlyph";
import { CHORD_ROWS } from "../keys/chords";
import { KeyChip } from "../keys/KeyChip";
import type { CapturedAction } from "../keys/registry";
import { PAD_ICON } from "../shelf/frame";
import { doorStatus, isDoor } from "../state/doorNode";
import { copy } from "./copy";
import type { Row } from "./entries";
import { Marked } from "./Marked";

const isEnded = (node: RailNode): boolean => isDoor(node) && node.ended_by !== undefined;

const wordOf = (row: Row): string => {
  if (row.kind === "gone") return copy.kindAgent;

  if (row.kind !== "thing") return "";

  switch (row.thing.kind) {
    case "node": return row.thing.node.kind === "agent" ? copy.kindAgent : copy.kindWorkstream;
    case "terminal": return copy.kindTerminal;
    case "todo": return copy.kindTodo;
    case "pad": return copy.kindPad;
    case "action": case "user": return copy.kindAction;
  }
};

const iconOf = (row: Row): IconName | null => {
  if (row.kind !== "thing") return ({ gone: "bot", make: "plus", retry: "x" } as const)[row.kind];

  switch (row.thing.kind) {
    case "node": return null;
    case "terminal": return "terminal";
    case "todo": return row.thing.done ? "square-check" : "square";
    case "pad": return PAD_ICON;
    case "action": case "user": return "right";
  }
};

export const keysOf = (action: CapturedAction) => action.value.startsWith("action:leader") ? action.keys : CHORD_ROWS.find(row => row.name === action.name)?.keys ?? action.keys;

const endOf = (row: Row): string => {
  if (row.end) return row.end;

  if (row.kind === "gone") return copy.removed;

  if (row.kind === "retry") return copy.retry;

  if (row.kind !== "thing") return "";

  if (row.thing.kind === "node") return isEnded(row.thing.node) ? copy.ended : row.hit ? "" : row.thing.home;

  return row.thing.kind === "terminal" ? row.thing.home : "";
};

export const SearchRow = (props: { row: Row; dismissed: (node: RailNode) => boolean; recording: string | null }) => {
  const node = () => props.row.kind === "thing" && props.row.thing.kind === "node" ? props.row.thing.node : undefined;
  const action = () => props.recording === null && props.row.kind === "thing" && props.row.thing.kind === "action" ? props.row.thing.action : undefined;

  return <span class="switcher-row">
    <Show when={iconOf(props.row)} fallback={<Show when={node()}>{shown => <KindGlyph kind={shownKind(doorStatus(shown()), props.dismissed(shown()))} />}</Show>}>{name => <Icon name={name()} />}</Show>
    <span class="switcher-kind">{wordOf(props.row)}</span>
    <span class="switcher-name" dir="auto">{props.row.label}</span>
    <Show when={props.row.hit}>{hit => <span class="switcher-words" dir="auto"><Marked text={hit().snippet} ranges={hit().ranges} /></span>}</Show>
    <Show when={action()} fallback={<Show when={props.recording ?? endOf(props.row)}>{end => <span class="switcher-owner" dir="auto">{end()}</span>}</Show>}>{shown => <KeyChip keys={keysOf(shown())} />}</Show>
  </span>;
};
