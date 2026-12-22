import { createSignal } from "solid-js";
import { captureFocus } from "../keys/focus";
import type { PadEditorHandle } from "./PadRichEditor";
import { stepOfHeading, walkSteps } from "./walkSteps";

type Reading = {
  kept: () => boolean;
  text: string;
  name: string;
  origin: () => string;
  initialFocus: ReturnType<typeof captureFocus>;
  editor: () => PadEditorHandle | undefined;
  save: () => Promise<void>;
  saved: () => boolean;
  act: (work: () => Promise<void>) => Promise<void>;
  release: () => void;
};

export const createPadReading = (o: Reading, shut: () => void) => {
  const [reading, setReading] = createSignal(!o.kept() && o.text.trim() !== "");
  const [walkAt, setWalkAt] = createSignal<number | undefined>(undefined);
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

  const finish = () => {
    const close = document.activeElement?.closest(".drawer, .pad-centre")?.querySelector<HTMLElement>(".close, .pad-spine");

    close?.focus({ preventScroll: true });
    shut();
  };

  return { reading, walkAt, edit, done, finish, editFocus: () => editFocus, mount };
};
