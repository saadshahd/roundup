import { Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { copy } from "./copy";
import { wholeWord } from "./nameLine";
import { PadChangesAction, type Changes } from "./PadChanges";

/** PV1: the Drawer's top bar: the title and the Pad's icon-only actions with Edit at the end. */
export const PadHead = (props: {
  /** PA8: sits above the title row. */
  above?: JSX.Element;
  /** PA8: sits under the title row. */
  below?: JSX.Element;
  heading: JSX.Element;
  reading: boolean;
  deleted: boolean;
  changes: Changes;
  deleteBlocked: boolean;
  onExport: () => void;
  onDelete: () => void;
  onEdit: () => void;
  onDone: () => void;
}) => (
  <header class="pad-head">
    {props.above}
    <div class="pad-head-row">
      <span class="pad-head-title">{props.heading}</span>
      <div class="pad-actions">
        <IconButton style={wholeWord} aria-label={copy.exportMd} onClick={props.onExport}><Icon name="export" /></IconButton>
        <PadChangesAction changes={props.changes} />
        <Show when={!props.deleted}>
          <IconButton icon="delete" style={wholeWord} aria-label={copy.delete} disabled={props.deleteBlocked} onClick={props.onDelete}><Icon name="trash" /></IconButton>
        </Show>
        <span class="pad-actions-divider" aria-hidden="true" />
        <Show when={props.reading} fallback={<IconButton class="pad-done" style={wholeWord} aria-label={copy.done} onClick={props.onDone}><Icon name="check" /></IconButton>}>
          <IconButton style={wholeWord} aria-label={copy.edit} tooltip={`${copy.edit}  E`} disabled={props.deleted} onClick={props.onEdit}><Icon name="edit" /></IconButton>
        </Show>
      </div>
    </div>
    {props.below}
  </header>
);
