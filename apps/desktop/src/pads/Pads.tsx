import { plainFailure } from "../app/refusalCopy";
import { createEventListener } from "@solid-primitives/event-listener";
import { applied, applying } from "../app/pending";
import { age } from "../shelf/Age";
import { exportPad } from "./padExport";
import { focusTarget, queueFocus } from "../keys/focus";
import { modalOpen, registerKeys } from "../keys/registry";
import { CHORD_ROWS } from "../keys/chords";
import { CopyButton, createCopyFeedback } from "../ui/CopyButton";
import { contextMenu, linkEntries, openOnRelease } from "../ui/contextMenu";
import * as v from "valibot";
import { Editable } from "../ui/Editable";
import { NameField } from "../ui/NameField";
import { RenameMark } from "../ui/RenameShell";
import { slideRow } from "../ui/rowSlide";
import { ReducedMotionContext } from "../app/reducedMotion";
import { createCutTitle } from "../ui/cutTitle";
import { copy } from "./copy";
import { createSelection } from "../shelf/selection";
import { shelfRowKeys } from "../shelf/keys";
import { createBulkDelete, ShelfActions } from "../shelf/BulkDelete";
import { failureOf } from "../app/failureOf";
import { Icon } from "../ink/Icon";
import { registerOpener } from "../shelf/openItem";
import { PAD_ICON } from "../shelf/frame";
import { EmptyState } from "../ink/EmptyState";

import { createEffect, createMemo, createProjection, createSignal, For, onCleanup, Show, untrack, useContext, type Accessor, type ComponentProps, type Setter } from "solid-js";
import type { PadRow } from "@contracts/pad/PadRow";
import type { ArchivedPad } from "@contracts/pad/ArchivedPad";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { failedLabel } from "../ink/failedLabel";
import { ShelfRow } from "../ink/ShelfRow";
import { useConnectedProject, useCreation } from "../state/connectedProject";
import { createFailure, type Failure } from "./failure";
import type { App } from "../app/seam";
import { shownPads } from "./shownPads";
import { shelfScope } from "../shelf/scope";
import { createDraftField } from "../state/draftField";
import { padTitle } from "./padCutTitle";
import { usePadList } from "./padList";
import { createPadArchive } from "./padArchive";
import { PadArchiveRows } from "./PadArchiveRows";
import { createPadQuery, walkPadStops, PadSearch } from "./PadSearch";
import { PadsUnread } from "./PadsUnread";
import { useDisplayNow } from "../state/clock";
import { usePadRead } from "./padRead";
import { createRowReveal } from "../ui/rowReveal";
import { selectionOf } from "../state/storage";

const NameRecovery = (props: { app: Pick<App, "writeClipboardText">; text: string; failure: Failure; label: string; discard: () => void }) => <>
  <CopyButton app={props.app} text={props.text} onSuccess={() => props.failure.clear()} onFailure={error => props.failure.show(copy.copyDraftFailure(String(error)))}>{props.label}</CopyButton>
  <button data-button="quiet" type="button" onClick={() => props.discard()}>{copy.discardRevision}</button>
</>;

const createPadFailure = (pads: () => readonly PadRow[]) => {
  const [itemFailure, setItemFailure] = createSignal<{ incarnation: string; message: string; action: string } | null>(null, { ownedWrite: true });

  const reportItemFailure = (pad: PadRow, message: string | null, action: string) => {
    if (message !== null) {
      if (pads().some(current => current.incarnation === pad.incarnation)) setItemFailure({ incarnation: pad.incarnation, message, action });
    } else {
      if (itemFailure()?.incarnation === pad.incarnation) setItemFailure(null);
    }
  };

  createEffect(createMemo(() => {
    const failed = itemFailure();

    return failed !== null && !pads().some(pad => pad.incarnation === failed.incarnation);
  }), (orphaned) => {
    if (orphaned) setItemFailure(null);
  });

  const itemLabel = () => {
    const item = itemFailure();

    return item ? failedLabel(item.action, item.message) : undefined;
  };

  return { itemFailure, setItemFailure, reportItemFailure, itemLabel };
};

const createPadResults = (connected: ReturnType<typeof useConnectedProject>, shown: ReturnType<typeof shownPads>, archive: ReturnType<typeof createPadArchive>, query: ReturnType<typeof createPadQuery>) => {
  const placeName = (home: string | null) => connected.rail.nodes.find(node => node.kind === "workstream" && node.id === home)?.name ?? connected.project.name;
  const homeName = (pad: PadRow) => placeName(pad.home);

  const needing = createMemo<readonly PadRow[]>(previous => query.searching() && previous ? previous
    : shown().filter(pad => pad.need && !archive.holds(pad.incarnation)).toSorted((a, b) => b.need!.at - a.need!.at));

  const found = createMemo(() => shown().filter(pad => !archive.holds(pad.incarnation)
    && (query.searching() ? query.matches(pad.name, padTitle(pad, connected.rail.nodes), homeName(pad)) : !pad.need)).toSorted((a, b) => b.updated_at - a.updated_at));

  const foundArchived = createMemo(() => query.searching() ? archive.entries().filter(entry => query.matches(entry.name, entry.home_name ?? placeName(entry.home))) : archive.entries());

  return { placeName, homeName, needing, found, foundArchived };
};

const PadResults = (props: { rows: ComponentProps<typeof PadRows>; query: ReturnType<typeof createPadQuery>; archive: ReturnType<typeof createPadArchive>; archived: Accessor<readonly ArchivedPad[]>; placeName: (home: string | null) => string; open: (name: string) => void }) => (
  <div class="pads-results" data-searching={props.query.searching() ? "true" : undefined}>
    <PadRows {...props.rows} />
    <Show when={props.query.searching() && props.rows.found().length === 0 && props.archived().length === 0}><p class="pads-line" role="status"><span class="pads-line-text">{copy.noMatch(props.query.text().trim())}</span></p></Show>
    <PadArchiveRows archive={props.archive} found={props.archived} leads={props.query.searching() && props.rows.found().length === 0} searching={props.query.searching()} homeName={props.placeName} open={props.open} />
  </div>
);

export const Pads = () => {
  const connected = useConnectedProject();
  const shelf = useContext(ShelfActions);

  const list = usePadList();
  const pads = list.pads;
  const creation = { surface: "pads", object: "creation", recipient: null };

  const retentionProblem = () => {
    const problem = connected.drafts.problem();

    return problem && (!problem.destination || (problem.destination.surface === creation.surface && problem.destination.object === creation.object)) ? problem : invalid() ? { cause: "invalid" } : null;
  };

  const nameLabel = copy.copyField(copy.draftField("name").toLowerCase());
  const restored = untrack(() => connected.drafts.list().filter(draft => draft.destination.surface === "pads" && draft.destination.object === "creation" && draft.destination.recipient === null).at(-1));
  const [naming, setNaming] = createSignal(false);
  createEffect(naming, (active) => active ? connected.drafts.editor(creation) : undefined);
  const parsed = restored ? v.safeParse(v.object({ name: v.string(), home: v.nullable(v.string()) }), restored.value) : null;
  const [invalid, setInvalid] = createSignal(Boolean(parsed && !parsed.success));
  const [name, setName] = createSignal(parsed?.success ? parsed.output.name : "");
  const draft = createDraftField(connected.drafts, creation, v.object({ name: v.string(), home: v.nullable(v.string()) }), restored);
  let input: HTMLInputElement | undefined;
  const [nameField, setNameField] = createSignal<HTMLInputElement>();
  let home = parsed?.success ? parsed.output.home : null;
  const kept = () => draft.value().success;

  const capture = (text = name()) => {
    if (invalid()) return;
    const caret = input ? selectionOf(input) : null;
    draft.keep({ name: text, home }, caret);
  };

  const forget = () => { void draft.discard(); setName(""); };

  const failure = createFailure();
  const listNote = dismissable(() => (list.loaded() ? list.failure() : null) ?? (retentionProblem() ? copy.draftRetention(connected.project.name, copy.pad, retentionProblem()!.cause) : null));
  const { itemFailure, setItemFailure, reportItemFailure, itemLabel } = createPadFailure(pads);
  createMessageToast({ started: true,
    get message() { return itemFailure()?.message ?? failure.message() ?? listNote.message(); }, dismiss: () => itemFailure() ? setItemFailure(null) : failure.message() ? failure.clear() : listNote.dismiss(),
    get content() { return itemLabel(); }, get recover() { return retentionProblem() ? { run: () => connected.drafts.retry(), label: copy.storageRetry } : undefined; },
    get action() { return <Show when={retentionProblem()}><NameRecovery app={connected.app} text={name()} failure={failure} label={nameLabel} discard={() => { forget(); setInvalid(false); }} /></Show>; },
  });
  const scope = shelfScope(connected);

  const create = () =>
    failure.run(async () => {
      if (!name().trim()) return;
      capture();
      const target = name().trim();
      const targetHome = home;
      let action: string = copy.addPad;
      draft.save();

      const sent = await draft.send(() => applying(async () => {
        await applied(() => connected.app.rpc("pad.create", { name: target, text: null })); padRead.created(target);

        if (targetHome !== null) {
          action = copy.moveItem(target);
          await applied(() => connected.app.rpc("pad.move", { name: target, home: targetHome }));
        }
      }));

      try {
        if (sent.kind === "unknown") failure.show(copy.draftStatus.unknown);
        else if (sent.kind === "applied" && name().trim() === target) setName("");
        else if (sent.kind === "refused") throw new Error(copy.failed(action, plainFailure(sent.error)));
      } finally {
        await list.reload();
      }
    });

  createEventListener(nameField, "keydown", (event) => {
    if (event.key !== "Enter" && event.key !== "Escape") return;
    event.preventDefault();

    if (event.key === "Enter" && name().trim()) void create();
    else { setNaming(false); focusTarget("shelf.search")?.focus(); }
  });

  const shown = shownPads(connected, list);
  const padRead = usePadRead(list);
  const archive = createPadArchive(connected, list);
  const query = createPadQuery(archive.release);
  const { placeName, homeName, needing, found, foundArchived } = createPadResults(connected, shown, archive, query);
  const [section, setSection] = createSignal<HTMLElement>();
  createEventListener(section, "keydown", walkPadStops, { capture: true });

  const selection = createSelection(() => found().map((pad) => pad.incarnation), () => connected.rail.selected() ?? "overview");

  const openPad = (pad: PadRow) => {
    const name = pad.name;
    connected.padCentre.open(name, { onLateFailure: message => reportItemFailure(pad, message, copy.openDraft), onFailureCleared: () => reportItemFailure(pad, null, copy.openDraft) });
  };

  const bulk = createBulkDelete({
    app: connected.app,
    selected: selection.selected,
    afterRemoval: selection.afterRemoval,
    focused: selection.focused,
    targets: () => found().map((pad) => ({ id: pad.incarnation, label: pad.name })),
    context: () => connected.rail.selected() ?? "overview",
    noun: copy.pads, replace: selection.replace, clear: selection.clear, cancelSelection: selection.cancel,
    blocked: () => connected.drafts.undo.pending() || connected.drafts.undo.uncertain(),
    remove: (ids) => connected.drafts.undo.removePads(pads().filter(pad => ids.includes(pad.incarnation)), shelf ? "shelf" : "pads"),
    reload: async () => {
      await list.reload();

      return list.failure();
    },
  });

  shelfRowKeys({
    focused: selection.focused, clicked: selection.clicked, move: selection.move,
    exportPad: async incarnation => {
      const pad = pads().find(pad => pad.incarnation === incarnation);

      if (!pad) return;
      const name = pad.name;

      const message = await failureOf(async () => {
        await exportPad(connected.app, name);
      });

      if (message !== null) reportItemFailure(pad, message, copy.exportMd);
    },
    remove: name => bulk.ask(false, name),
  });

  useCreation("pad", targetHome => {
    if (kept() && home !== targetHome) forget();

    home = targetHome;
    setNaming(true);
  });

  const openField = () => {
    failure.clear();

    if (!kept()) home = scope.home();
    setNaming(true);
  };

  const isEmpty = createMemo(() => list.loaded() && shown().length === 0 && archive.entries().length === 0 && !archive.failed());
  const unread = () => !list.loaded() && list.failure() !== null;

  return (
    <section data-history-region={shelf ? "shelf" : "pads"} aria-label={copy.pads} class="pads-tab" ref={setSection}>
      <Show when={isEmpty() && !naming() && !failure.message() && !list.failure() && !itemFailure()}>
        <EmptyState art="reading-side" {...{ title: copy.noPadsYet }} line={copy.emptyPadsLine} action={<button type="button" data-button="primary" onClick={() => openField()}>{copy.addPadWord}</button>} />
      </Show>
      <Show when={unread()}><PadsUnread text={copy.unread} retry={() => list.reload()} /></Show>
      <Show when={!list.loaded() && !unread()}><p class="pads-line" role="status" aria-busy="true"><span class="pads-line-text">{copy.surfaceLoading(copy.pads)}</span></p></Show>
      <Show when={list.loaded() && !isEmpty()}>
        <PadNeeds needing={needing} homeName={homeName} open={openPad} />
        <PadSearch query={query} live={shown().length} archived={archive.count()} />
      </Show>
      <Show when={naming()}>
        <div class="shelf-list">
          <ShelfRow glyph={<Icon name={PAD_ICON} />} class="entry-row pad-inset">
            <Editable.Root edit value={name()} readOnly={invalid()} selectOnFocus={false} submitMode="none" onValueChange={({ value }) => { setName(value); capture(value); }}>
            <Editable.Input spellcheck="false" autocorrect="off" autocapitalize="off" type="text" class="entry-field shelf-title field-inline" aria-label={copy.padName} placeholder={copy.newPadPlaceholder} value={name()}
              ref={(element) => {
                input = element;
                setNameField(element);
                queueFocus(() => {
                  if (!element.isConnected) return;
                  element.focus();

                  if (restored?.selection) element.setSelectionRange(restored.selection.start, restored.selection.end, restored.selection.direction);
                });
              }}
              onInput={(event) => { const { value } = event.currentTarget; setName(value); capture(value); }}
              onSelect={() => { if (kept()) capture(); }}
              onBlur={() => { if (!name().trim()) setNaming(false); }} />
            </Editable.Root>
          </ShelfRow>
        </div>
      </Show>
      <Show when={list.loaded() && !isEmpty()}>
        <PadResults rows={{ selection, bulk, pads, found, searching: query.searching(), homeName, onItemFailure: reportItemFailure, open: openPad }} query={query} archive={archive} archived={foundArchived} placeName={placeName} open={name => connected.padCentre.open(name)} />
      </Show>

      <bulk.Bar />
    </section>
  );
};

const NeedRow = (props: { pad: PadRow; home: string; open: () => void }) => {
  const { rail, padCentre: centre } = useConnectedProject();
  const title = () => padTitle(props.pad, rail.nodes);
  const cut = createCutTitle(title);
  const why = createCutTitle(() => props.pad.need!.why);

  return (
  <ShelfRow class="pad-inset" role="listitem" data-open={centre.current()?.name === props.pad.name ? "true" : undefined} glyphClass={centre.current()?.name === props.pad.name ? "glyph-accent" : undefined} glyph={<Icon name={PAD_ICON} />}>
    <div class="pad-row-head">
      <button type="button" class="pad-name" data-pad-stop data-pad-need={props.pad.name} onClick={() => props.open()}>
        <span {...cut.attrs()} class="shelf-title">{title()}</span>
      </button>
    </div>
    <span {...why.attrs()} class="pads-need-meta"><span class="pads-need-kind">{props.pad.need!.kind}</span> <span>{copy.needWhere(props.pad.need!.why, props.home)}</span></span>
  </ShelfRow>
  );
};

const LEADING_NEEDS = 3;

const PadNeeds = (props: { needing: Accessor<readonly PadRow[]>; homeName: (pad: PadRow) => string; open: (pad: PadRow) => void }) => {
  const [open, setOpen] = createSignal(false);
  const lead = () => props.needing().length > LEADING_NEEDS + 1 ? props.needing().slice(0, LEADING_NEEDS) : props.needing();
  const rest = () => props.needing().slice(lead().length);

  const Rows = (rows: { pads: readonly PadRow[] }) => <div class="shelf-list" role="list">
    <For each={rows.pads} keyed={pad => pad.incarnation}>{pad => <NeedRow pad={pad()} home={props.homeName(pad())} open={() => props.open(pad())} />}</For>
  </div>;

  return (
    <Show when={props.needing().length > 0}>
      <section class="pads-needs" aria-label={copy.forYou}>
        <Rows pads={lead()} />
        <Show when={rest().length > 0}>
          <button type="button" class="pads-line row-wash" data-pad-stop aria-expanded={open() ? "true" : "false"} onClick={() => setOpen(on => !on)}>
            <span class="pads-line-text">{copy.moreNeed(rest().length)}</span><Icon name={open() ? "down" : "right"} />
          </button>
          <Show when={open()}><Rows pads={rest()} /></Show>
        </Show>
      </section>
    </Show>
  );
};

const PadRows = (props: {
  selection: ReturnType<typeof createSelection<string>>;
  bulk: ReturnType<typeof createBulkDelete<string>>;
  pads: Accessor<readonly PadRow[]>;
  found: Accessor<readonly PadRow[]>;
  searching: boolean;
  homeName: (pad: PadRow) => string;
  onItemFailure: (pad: PadRow, message: string | null, action: string) => void;
  open: (pad: PadRow, source: "key" | "pointer") => void;
}) => {
  const picked = createProjection(() => Object.fromEntries(props.selection.selected().map(incarnation => [incarnation, true])));
  const isSelected = (incarnation: string) => picked[incarnation] === true;

  return (
    <div class="shelf-list" role="list">
      <For each={props.found()} keyed={pad => pad.incarnation}>{pad => <PadRow {...props} pad={pad()} isSelected={isSelected} />}</For>
    </div>
  );
};

const selectedPad = (selection: Parameters<typeof PadRows>[0]["selection"], incarnation: string, name: string) => (selection.focused() ?? selection.selected()[0]) === incarnation ? name : undefined;

const PadRow = (props: Parameters<typeof PadRows>[0] & { pad: PadRow; isSelected: (incarnation: string) => boolean }) => {
  const connected = useConnectedProject();
  const pad = untrack(() => props.pad);
  const copied = createCopyFeedback();
  const now = useDisplayNow(() => true);
  const useList = usePadList();
  const [editing, setEditing] = createSignal(false);
  const [asked, setAsked] = createSignal<string | null>(null);

  createEffect(() => pad.name, () => { setAsked(null); }, { defer: true });

  let row: HTMLButtonElement | undefined;
  const [rowField, setRowField] = createSignal<HTMLButtonElement>();

  createEventListener(rowField, "keydown", (event) => {
    props.bulk.key(event);

    if (!event.defaultPrevented && !props.bulk.pending()) props.selection.key(pad.incarnation, event);
  });
  const reduced = useContext(ReducedMotionContext);
  const frame = () => row?.closest<HTMLElement>("[data-incarnation]");

  const renamePad = async (text: string, base: string, version: string | null) => {
    const result = await applying(() => connected.app.rpc("pad.rename", { name: base, newName: text, expectedIncarnation: version! }));

    if (result.kind === "refused") throw result.error;

    if (result.kind === "pending") setAsked(text);

    await useList.reload(update => slideRow({ scope: frame()?.closest("section") ?? document.body, rows: "[data-incarnation]", moved: frame, update, reduced: reduced?.() === true }));
  };

  const closeName = (restore = true) => { setEditing(false);

 if (restore) queueMicrotask(() => row?.focus()); };

  const open = (source: "key" | "pointer") => props.open(pad, source);

  onCleanup(registerOpener("pad", name => {
    if (name !== pad.name) return false;
    props.selection.replace([pad.incarnation]);
    open("key");

    return true;
  }, () => untrack(() => selectedPad(props.selection, pad.incarnation, pad.name))));

  const rename = () => { setEditing(true); };

  registerKeys({ kind: "layer", element: () => row, active: () => document.activeElement === row && !modalOpen(), modal: false }, CHORD_ROWS.filter(action => action.name === "todo.open-draft" || action.name === "rail.rename").map(action => ({
    action, searchable: false as const,
    when: (event: KeyboardEvent) => event.target === row && !event.isComposing,
    capture: (focus: Element | null) => {
      const name = pad.name;
      const incarnation = pad.incarnation;

      return {
        available: () => focus === row && row?.isConnected === true && document.activeElement === row
          && !row.closest("[hidden], [inert]") && !editing() && !props.bulk.pending() && !modalOpen()
          && props.pads().some(current => current.incarnation === incarnation && current.name === name),
        invoke: () => { if (action.name === "todo.open-draft") open("key"); else rename(); },
      };
    },
  })));

  const nameCut = createCutTitle(() => pad.name);
  const reveal = createRowReveal(() => props.isSelected(pad.incarnation));

  return (
          <ShelfRow
            {...reveal}
            data-pad={pad.name}
            data-incarnation={pad.incarnation}
            data-pad-first={props.searching && props.found()[0]?.incarnation === pad.incarnation ? "" : undefined}
            data-editing={String(editing())}
            data-selected={props.isSelected(pad.incarnation) ? "true" : undefined}
            data-open={connected.padCentre.current()?.name === pad.name ? "true" : undefined}
            data-shelf-row
            onContextMenu={(event: MouseEvent) => openOnRelease(event, (x, y) => void contextMenu(connected.app, [
              { id: "open", label: copy.openDraft, run: () => open("pointer") },
              { id: "rename", label: copy.rename, run: rename },
              ...linkEntries(connected.app, { kind: "pad", id: pad.name }, connected.rail.nodes, (node) => connected.rail.exitOf(node) === null, message => props.onItemFailure(pad, message, copy.link), () => props.onItemFailure(pad, null, copy.link), copied),
              { id: "delete", label: copy.delete, run: () => { props.selection.replace([pad.incarnation]); props.bulk.ask(false, pad.incarnation); } },
            ], x, y))}
            class="pad-inset" role="listitem" tabindex="-1"
            glyphClass={connected.padCentre.current()?.name === pad.name ? "glyph-accent" : undefined}
            glyph={<Icon name={PAD_ICON} />}
            connections={<RenameMark object={`pad:${pad.incarnation}`} />}
          >
            <div class="pad-row-head">
            <Show when={!editing()} fallback={<NameField object={`pad:${pad.incarnation}`} name={pad.name}
              version={() => Promise.resolve(pad.incarnation)} commit={renamePad} close={closeName} fail={message => props.onItemFailure(pad, message, copy.rename)} />}>
            <button
              type="button"
              class="pad-name"
                            aria-busy={asked() !== null ? "true" : undefined}
              aria-pressed={props.selection.selected().includes(pad.incarnation) ? "true" : "false"}
              ref={(element) => {
                row = element;
                props.selection.register(pad.incarnation, element);
                setRowField(element);
              }}
              data-pad-stop
              onClick={(event) => {
                if (props.bulk.pending()) return;

                if (event.shiftKey || event.metaKey) { props.selection.click(pad.incarnation, event); row?.focus(); }
                else open("pointer");
              }}

            >
              <span {...nameCut.attrs()} class="shelf-title">{copied.copied() ? copy.copied : asked() ?? padTitle(pad, connected.rail.nodes)}</span>
            </button>
            </Show>
            </div>
            <span class="pads-row-meta">{copy.needWhere(props.homeName(pad), age(pad.updated_at, now()))}</span>
          </ShelfRow>
  );
};
