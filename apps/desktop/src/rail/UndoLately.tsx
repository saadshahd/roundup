import { CHORDS } from "../keys/chords";
import { KeyChip } from "../keys/KeyChip";
import { copy } from "./copy";
import { ownKeys } from "./rows";

export const UndoLately = (props: { undo: () => void }) => (
  <button type="button" data-button="quiet" class="rail-undo" {...ownKeys} onClick={event => { event.stopPropagation(); event.preventDefault(); props.undo(); }}>{copy.undo}<KeyChip keys={CHORDS["edit.undo"].keys} /></button>
);
