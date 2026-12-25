import { CHORDS } from "../keys/chords";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";

export const UndoBody = (props: { line: string; undo: () => void }) => (
  <div class="undo-toast">
    <span class="undo-toast-line">{props.line}</span>
    <Tip below kind="fixed" name={copy.undo} text={copy.undo} chord={CHORDS["edit.undo"]}>
      {(trigger) => <button {...trigger({ onClick: () => props.undo() })} type="button" data-button="quiet" class="undo-toast-undo">{copy.undo}</button>}
    </Tip>
  </div>
);
