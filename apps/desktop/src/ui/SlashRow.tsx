import type { SlashRow } from "../state/sessionCommands";
import "./SlashRow.css";

export const SlashRowView = (props: { row: SlashRow; word: string }) => {
  const start = () => props.row.label.toLowerCase().indexOf(props.word.toLowerCase());
  const end = () => start() + props.word.length;

  return <>
    <span class="app-slash-name"><span class="app-mention-name">/{props.row.label.slice(0, start())}<mark>{props.row.label.slice(start(), end())}</mark>{props.row.label.slice(end())}</span>{props.row.hint && <span class="app-slash-hint">{props.row.hint}</span>}</span>
    <span class="app-slash-description">{props.row.description}</span>
    <span class="app-slash-source">{props.row.source}</span>
  </>;
};

export const isSlashRow = (item: { value: string; label: string }): item is SlashRow => "description" in item;
