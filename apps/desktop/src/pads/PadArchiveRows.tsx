import { createSignal, For, Show, type Accessor } from "solid-js";
import type { ArchivedPad } from "@contracts/pad/ArchivedPad";
import { Icon } from "../ink/Icon";
import { ShelfRow } from "../ink/ShelfRow";
import { age } from "../shelf/Age";
import { PAD_ICON } from "../shelf/frame";
import { useDisplayNow } from "../state/clock";
import { BusyButton } from "../ui/BusyButton";
import { PadsUnread } from "./PadsUnread";
import { createCutTitle } from "../ui/cutTitle";
import { copy as sharedCopy } from "../sharedCopy";
import { copy } from "./copy";
import type { Fate, PadArchive } from "./padArchive";

type RowProps = { entry: ArchivedPad; first: boolean; archive: PadArchive; homeName: (home: string | null) => string; open: (name: string) => void };

const fateText = (fate: Fate, homeName: RowProps["homeName"]) => {
  switch (fate.kind) {
    case "restoring": return copy.restoring;
    case "putting-back": return copy.puttingBack;
    case "restored": return copy.restoredTo(homeName(fate.home));
    case "refused": return fate.why === "name-taken" ? copy.nameTaken : copy.notRestored;
  }
};

const ArchivedRow = (props: RowProps) => {
  const now = useDisplayNow(() => true);
  const fate = () => props.archive.fate(props.entry);
  const live = () => fate()?.kind === "restored" || fate()?.kind === "putting-back";
  const busy = () => fate()?.kind === "restoring" || fate()?.kind === "putting-back";
  const cut = createCutTitle(() => props.entry.name);
  const [stuck, setStuck] = createSignal(false);

  const restore = async () => { if (!busy() && await props.archive.restore(props.entry)) props.open(props.entry.name); };

  const activate = () => (live() ? props.open(props.entry.name) : restore());

  const putBack = async () => { if (!busy()) setStuck(!await props.archive.putBack(props.entry)); };

  return (
    <ShelfRow class="pad-inset pad-archived" role="listitem" data-pad-archived={props.entry.name} data-fate={fate()?.kind} data-pad-first={props.first ? "" : undefined} glyph={<Icon name={live() ? PAD_ICON : "archive"} />}
      connections={<span class="pad-row-action">
        <BusyButton kind="icon" aria-label={live() ? copy.putBack : copy.restore} busy={busy()} busyLabel={live() ? copy.puttingBack : copy.restoring} onClick={() => void (live() ? putBack() : restore())}>
          <Icon name={live() ? "archive" : "archive-arrow-up"} />
        </BusyButton>
      </span>}>
      <button type="button" class="pad-name" data-pad-stop onClick={activate}>
        <span {...cut.attrs()} class="shelf-title">{props.entry.name}</span>
      </button>
      <span class="pads-row-meta" role="status">
        <Show when={fate()} fallback={sharedCopy.dotted(props.entry.home_name ?? props.homeName(props.entry.home), age(props.entry.updated_at, now()))}>
          {found => <span class={found().kind === "refused" || stuck() ? "pads-refused" : undefined}>{stuck() ? copy.notPutBack : fateText(found(), props.homeName)}</span>}
        </Show>
      </span>
    </ShelfRow>
  );
};

export const PadArchiveRows = (props: Omit<RowProps, "entry" | "first"> & { leads: boolean; found: Accessor<readonly ArchivedPad[]>; searching: boolean }) => {
  const [open, setOpen] = createSignal(false);
  const shown = () => props.searching || open();
  const count = () => props.searching ? props.found().length : props.archive.count();

  return <>
    <Show when={props.archive.failed()}><PadsUnread text={copy.archiveUnread} retry={props.archive.reload} /></Show>
    <Show when={props.found().length > 0}>
      <Show when={!props.searching} fallback={<p class="pads-line"><Icon name="archive" /><span class="pads-line-text">{copy.archived(count())}</span></p>}>
        <button type="button" class="pads-line row-wash" data-pad-stop aria-expanded={open() ? "true" : "false"} onClick={() => { if (open()) props.archive.release(); setOpen(on => !on); }}>
          <Icon name="archive" /><span class="pads-line-text">{copy.archived(count())}</span><Icon name={open() ? "down" : "right"} />
        </button>
      </Show>
      <Show when={shown()}>
        <div class="shelf-list" role="list">
          <For each={props.found()} keyed={entry => entry.incarnation}>{(entry, index) => <ArchivedRow entry={entry()} first={props.leads && index() === 0} archive={props.archive} homeName={props.homeName} open={props.open} />}</For>
        </div>
      </Show>
    </Show>
  </>;
};
