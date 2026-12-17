import { createSignal } from "solid-js";
import { captureFocus } from "../keys/focus";
import type { PadEditorHandle } from "./PadRichEditor";
import { stepOfHeading, walkSteps } from "./walkSteps";

type Reading = {
  /** A kept draft or an invalid Pad opens in Edit. */
  kept: () => boolean;
  text: string;
  name: string;
  origin: () => string;
  initialFocus: ReturnType<typeof captureFocus>;
  editor: () => PadEditorHandle | undefined;
  save: () => Promise<void>;
  /** Whether what the editor holds is saved with no failure showing. */
  saved: () => boolean;
  act: (work: () => Promise<void>) => Promise<void>;
  /** The editor unmounts: the handle it gave is stale. */
  release: () => void;
};

/** PW11, PW12: whether a Pad shows as its walk, the step it returns to, and the Edit and Done actions between the two. */
export const createPadReading = (o: Reading, shut: () => void) => {
  const [reading, setReading] = createSignal(!o.kept() && o.text.trim() !== "");
  const [walkAt, setWalkAt] = createSignal<number | undefined>(undefined);
  /** PW11: `first` holds until Edit is pressed, so only the editor mounted at open restores a draft or scrolls to a heading. */
  const mount = { first: true };
  let editFocus = o.initialFocus;

  const edit = () => {
    editFocus = captureFocus();
    mount.first = false;
    setReading(false);
  };

  const done = () => o.act(async () => {
    await o.save();

    if (!o.saved()) return;

    const heading = o.editor()?.caretHeading();
    const at = heading ? stepOfHeading(walkSteps(o.origin(), o.name), heading) : -1;

    setWalkAt(at >= 0 ? at : undefined);
    o.release();
    setReading(true);
  });

  /** U8081: a finished walk closes the Pad; the Drawer hands focus to the centre pane, or back to where the Pad opened from. */
  const finish = () => {
    const close = document.activeElement?.closest(".drawer, .pad-centre")?.querySelector<HTMLElement>(".close, .pad-spine");

    // The Finish control leaves with the walk, and focus must still be in the Drawer when it closes.
    close?.focus({ preventScroll: true });
    shut();
  };

  return { reading, walkAt, edit, done, finish, editFocus: () => editFocus, mount };
};
