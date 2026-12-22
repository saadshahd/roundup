import { CHORDS } from "../keys/chords";
import { KeyChip } from "../keys/KeyChip";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { copy } from "./copy";

export const UndoBody = (props: { line: string; undo: () => void; close: () => void }) => (
  <div class="undo-toast">
    <span class="undo-toast-glyph" aria-hidden="true"><Icon name="warning" /></span>
    <span class="undo-toast-line">{props.line}</span>
    <button type="button" data-button="quiet" class="undo-toast-undo" onClick={() => props.undo()}>{copy.undo}<KeyChip keys={CHORDS["edit.undo"].keys} /></button>
    <IconButton bare icon="close" aria-label={copy.close} onClick={() => props.close()}><Icon name="x" /></IconButton>
  </div>
);
