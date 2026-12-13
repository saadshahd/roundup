import { plainFailure } from "../app/refusalCopy";
import { makeEventListener } from "@solid-primitives/event-listener";
import { applied, applying } from "../app/pending";
import { Age } from "../shelf/Age";
import { exportPad } from "./padExport";
import { queueFocus } from "../keys/focus";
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
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { failedLabel } from "../ink/failedLabel";
import { OpenButton } from "../ink/OpenButton";
import { ShelfRow } from "../ink/ShelfRow";
import { useConnectedProject, useCreation } from "../state/connectedProject";
import { createFailure, type Failure } from "./failure";
import type { App } from "../app/seam";
import { PadDrawer } from "./PadDrawer";
import { shownPads } from "./shownPads";
import { shelfScope } from "../shelf/scope";
import { ScopeAction } from "../shelf/ScopeAction";
import { createDraftField } from "../state/draftField";
import { usePadList } from "./padList";
import { createPadCleared } from "./padCleared";
import { usePadRead } from "./padRead";
import { createRowReveal } from "../ui/rowReveal";

/** The Pad name a retention failure keeps: Copy it, or discard it. */
const NameRecovery = (props: { app: Pick<App, "writeClipboardText">; text: string; failure: Failure; label: string; discard: () => void }) => <>
  <CopyButton app={props.app} text={props.text} onSuccess={() => props.failure.clear()} onFailure={error => props.failure.show(copy.copyDraftFailure(String(error)))}>{props.label}</CopyButton>
  <button data-button="quiet" type="button" onClick={() => props.discard()}>{copy.discardRevision}</button>
</>;

/** The failure of one action on one Pad. It shows while that Pad is listed: a late reply for a deleted source never brings its error back. */
const createPadFailure = (pads: () => readonly PadRow[]) => {
  const [itemFailure, setItemFailure] = createSignal<{ incarnation: string; message: string; action: string } | null>(null);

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

/** The Shelf's `pads` list; `pad.list` logs no Touch, so refetching it on every `pad.changed` leaves no trace in Provenance. One fetch serves the list and any open Drawer. */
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
  let home = parsed?.success ? parsed.output.home : null;
  const kept = () => draft.value().success;

  const capture = (text = name()) => {
    if (invalid()) return;
    const caret = input ? { start: input.selectionStart ?? 0, end: input.selectionEnd ?? 0, direction: input.selectionDirection ?? "none" } : null;
    draft.keep({ name: text, home }, caret);
  };

  const forget = () => { void draft.discard(); setName(""); };

  let plusButton: HTMLButtonElement | undefined;
  const failure = createFailure();
  const listNote = dismissable(() => list.failure() ?? (retentionProblem() ? copy.draftRetention(connected.project.name, copy.pad, retentionProblem()!.cause) : null));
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
        await applied(() => connected.app.rpc("pad.create", { name: target, text: null })); padRead.created(target); // U7499b: the user's own Pad is read at its creation.

        if (targetHome !== null) {
          action = copy.moveItem(target);
          await applied(() => connected.app.rpc("pad.move", { name: target, home: targetHome }));
        }
      }));

      try {
        if (sent.kind === "unknown") failure.show(copy.draftStatus.unknown);
        // Only the submitted revision is consumed; text typed since stays.
        else if (sent.kind === "applied" && name().trim() === target) setName("");
        else if (sent.kind === "refused") throw new Error(copy.failed(action, plainFailure(sent.error)));
      } finally {
        await list.reload();
      }
    });

  const shown = shownPads(connected, list);
  const padRead = usePadRead(list);
  const needing = createMemo(() => shown().filter(pad => pad.need).toSorted((a, b) => b.need!.at - a.need!.at));
  const others = createMemo(() => shown().filter(pad => !pad.need).toSorted((a, b) => b.updated_at - a.updated_at));
  const homeName = (pad: PadRow) => connected.rail.nodes.find(node => node.kind === "workstream" && node.id === pad.home)?.name ?? connected.project.name;
  const search = createPadSearch(others, homeName);
  const cleared = createPadCleared(connected, list);
  const walked = () => search.searching() ? search.found() : [];

  const selection = createSelection(() => walked().map((pad) => pad.incarnation), () => connected.rail.selected() ?? "overview", incarnation => document.querySelector<HTMLButtonElement>(`.pads-tab [data-incarnation="${CSS.escape(incarnation)}"] .pad-name`));

  const openPad = (pad: PadRow, source: "key" | "pointer") => {
    const name = pad.name;
    connected.drawer.open(() => <PadDrawer name={name} pads={pads} onLateFailure={message => reportItemFailure(pad, message, copy.openDraft)} onFailureCleared={() => reportItemFailure(pad, null, copy.openDraft)} />, source, { kind: "pad", project: connected.project.path });
  };

  const bulk = createBulkDelete({
    app: connected.app,
    selected: selection.selected,
    afterRemoval: selection.afterRemoval,
    focused: selection.focused,
    targets: () => walked().map((pad) => ({ id: pad.incarnation, label: pad.name })),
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

  const rowButtons = new Map<string, HTMLButtonElement>();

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

  const isEmpty = createMemo(() => list.loaded() && shown().length === 0);

  return (
    <section data-history-region={shelf ? "shelf" : "pads"} aria-label={copy.pads} class="pads-tab">
      <ScopeAction tab="pads">
        <button
          data-button="add"
          type="button"
          aria-label={copy.addPad}
          class="shelf-add"
          ref={(button) => (plusButton = button)}
          onClick={() => openField()}
        >
          <Icon name="plus" />
          <span>{copy.pad}</span>
        </button>
      </ScopeAction>
      <Show when={isEmpty() && !naming() && !failure.message() && !list.failure() && !itemFailure()}>
        <EmptyState art="reading-side" {...{ title: copy.noPadsYet }} line={copy.emptyPadsLine} action={<button type="button" data-button="primary" onClick={() => openField()}>{copy.addPadWord}</button>} />
      </Show>
      <ForYou needing={needing} homeName={homeName} open={pad => openPad(pad, "pointer")} />
      <For each={cleared.lines()} keyed={clear => `${clear.workstream}:${clear.at}`}>{clear => (
        <p class="pads-cleared" data-pads-cleared={clear().workstream}>
          <span>{copy.clearedLine(clear().pads.length, connected.rail.nodes.find(node => node.id === clear().workstream)?.name ?? connected.project.name, clear().kept)}</span>
          <Show when={cleared.unrestored(clear()) > 0}><span>{copy.notRestored(cleared.unrestored(clear()))}</span></Show>
          <button type="button" data-button="quiet" onClick={() => void cleared.undo(clear())}>{copy.undo}</button>
        </p>
      )}</For>
      <OtherPads
        search={search}
        count={others().length}
        rows={{ selection, bulk, pads, found: search.found, homeName, onItemFailure: reportItemFailure, rowButtons, open: openPad }}
      />
      <Show when={naming()}>
        <div class="shelf-list">
          <ShelfRow glyph={<Icon name={PAD_ICON} />} class="entry-row pad-inset">
            <Editable.Root edit value={name()} readOnly={invalid()} selectOnFocus={false} submitMode="none" onValueChange={({ value }) => { setName(value); capture(value); }}>
            <Editable.Input spellcheck="false" autocorrect="off" autocapitalize="off" type="text" class="entry-field shelf-title field-inline" aria-label={copy.padName} placeholder={copy.newPadPlaceholder} value={name()}
              ref={(element) => {
                input = element;
                makeEventListener(element, "keydown", (event) => {
                  if (event.key === "Enter" && name().trim()) { event.preventDefault(); void create(); }
                  else if (event.key === "Escape" || (event.key === "Enter" && !name().trim())) {
                    event.preventDefault();
                    setNaming(false);
                    plusButton?.focus();
                  }
                });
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

      <bulk.Bar />
    </section>
  );
};

const ForYouRow = (props: { pad: PadRow; home: string; open: () => void }) => (
  <ShelfRow class="pad-inset" role="listitem" glyph={<Icon name={PAD_ICON} />}>
    <div class="pad-row-head">
      <button type="button" class="pad-name" data-pad-need={props.pad.name} onClick={() => props.open()}>
        <span class="shelf-title">{props.pad.name}</span>
      </button>
    </div>
    <span class="pads-need-meta"><span class="pads-need-kind">{props.pad.need!.kind}</span> <span>{copy.needWhere(props.pad.need!.why, props.home)}</span></span>
  </ShelfRow>
);

const ForYou = (props: { needing: Accessor<readonly PadRow[]>; homeName: (pad: PadRow) => string; open: (pad: PadRow) => void }) => (
  <section class="pads-for-you" aria-label={copy.forYou}>
    <h2 class="pads-section-title">{copy.forYou}</h2>
    <Show when={props.needing().length > 0} fallback={<p class="pads-nothing">{copy.nothingWaits}</p>}>
      <div class="shelf-list" role="list">
        <For each={props.needing()} keyed={pad => pad.incarnation}>{pad => <ForYouRow pad={pad()} home={props.homeName(pad())} open={() => props.open(pad())} />}</For>
      </div>
    </Show>
  </section>
);

/** The query and the matches among the Pads that need nothing; the field and rows show only while searching. */
const createPadSearch = (others: Accessor<readonly PadRow[]>, homeName: (pad: PadRow) => string) => {
  const [searching, setSearching] = createSignal(false);
  const [query, setQuery] = createSignal("");

  const found = createMemo(() => {
    const needle = query().trim().toLowerCase();

    return needle === "" ? others() : others().filter(pad => pad.name.toLowerCase().includes(needle) || homeName(pad).toLowerCase().includes(needle));
  });

  const close = () => { setSearching(false); setQuery(""); };

  return { searching, setSearching, query, setQuery, found, close };
};

const OtherPads = (props: { search: ReturnType<typeof createPadSearch>; count: number; rows: ComponentProps<typeof PadRows> }) => (
  <>
    <button type="button" class="pads-count-line" aria-expanded={props.search.searching() ? "true" : "false"} onClick={() => props.search.searching() ? props.search.close() : props.search.setSearching(true)}>
      <Icon name="search" />
      <span>{copy.otherPads(props.count)}</span>
    </button>
    <Show when={props.search.searching()}>
      <input type="text" class="pads-search field-inline" role="searchbox" aria-label={copy.findPad} placeholder={copy.findPad} spellcheck={false} autocomplete="off"
        value={props.search.query()}
        ref={element => queueFocus(() => element.isConnected && element.focus())}
        onInput={event => props.search.setQuery(event.currentTarget.value)}
        onKeyDown={event => { if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); props.search.close(); } }} />
      <PadRows {...props.rows} />
    </Show>
  </>
);

const PadRows = (props: {
  selection: ReturnType<typeof createSelection<string>>;
  bulk: ReturnType<typeof createBulkDelete<string>>;
  pads: Accessor<readonly PadRow[]>;
  found: Accessor<readonly PadRow[]>;
  homeName: (pad: PadRow) => string;
  onItemFailure: (pad: PadRow, message: string | null, action: string) => void;
  rowButtons: Map<string, HTMLButtonElement>;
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
  const pad = props.pad;
  const copied = createCopyFeedback();
  const useList = usePadList();
  const [editing, setEditing] = createSignal(false);
  // U5172a: a rename that got no reply shows the asked name, marked busy, until the Daemon's Event or a re-read changes the name.
  const [asked, setAsked] = createSignal<string | null>(null);

  createEffect(() => pad.name, () => { setAsked(null); }, { defer: true });

  let row: HTMLButtonElement | undefined;
  const reduced = useContext(ReducedMotionContext);
  const frame = () => row?.closest<HTMLElement>("[data-incarnation]");

  const renamePad = async (text: string, base: string, version: string | null) => {
    const result = await applying(() => connected.app.rpc("pad.rename", { name: base, newName: text, expectedIncarnation: version! }));

    if (result.kind === "refused") throw result.error;

    if (result.kind === "pending") setAsked(text);

    // The renamed row slides to its new place in one projection (U8132d).
    await useList.reload(update => slideRow({ scope: frame()?.closest("section") ?? document.body, rows: "[data-incarnation]", moved: frame, update, reduced: reduced?.() === true }));
  };

  const closeName = (restore = true) => { setEditing(false);

 if (restore) queueMicrotask(() => document.querySelector<HTMLElement>(`[data-incarnation="${CSS.escape(pad.incarnation)}"] .pad-name`)?.focus()); };

  const open = (source: "key" | "pointer") => props.open(pad, source);

  // U5240b: the Switcher opens a Pad through its Rail row, as a click then Enter on it does. U3721a: the focused or first selected row answers `⌘K B`.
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
            onClick={event => {
              if (!editing() && !props.bulk.pending() && event.target instanceof Element && !event.target.closest("button, input")) { props.selection.click(pad.incarnation, event); row?.focus(); }
            }}
            onDblClick={event => {
              if (!editing() && event.target instanceof Element && !event.target.closest("button, input")) open("pointer");
            }}
            data-incarnation={pad.incarnation}
            data-editing={String(editing())}
            data-selected={props.isSelected(pad.incarnation) ? "true" : undefined}
            data-shelf-row
            onContextMenu={(event: MouseEvent) => openOnRelease(event, (x, y) => void contextMenu(connected.app, [
              { id: "open", label: copy.openDraft, run: () => open("pointer") },
              { id: "rename", label: copy.rename, run: rename },
              ...linkEntries(connected.app, { kind: "pad", id: pad.name }, connected.rail.nodes, (node) => connected.rail.exitOf(node) === null, message => props.onItemFailure(pad, message, copy.link), () => props.onItemFailure(pad, null, copy.link), copied),
              { id: "delete", label: copy.delete, run: () => { props.selection.replace([pad.incarnation]); props.bulk.ask(false, pad.incarnation); } },
            ], x, y))}
            class="pad-inset" role="listitem" tabindex="-1"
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
                makeEventListener(element, "keydown", (event) => {
                  props.bulk.key(event);

                  if (!event.defaultPrevented && !props.bulk.pending()) props.selection.key(pad.incarnation, event);
                });

                if (element) props.rowButtons.set(pad.name, element);
                else props.rowButtons.delete(pad.name);
              }}
              onDblClick={() => open("pointer")}
              onClick={(event) => { if (!props.bulk.pending()) props.selection.click(pad.incarnation, event); row?.focus(); }}

            >
              <span {...nameCut.attrs()} class="shelf-title" onDblClick={event => { event.stopPropagation(); rename(); }}>{copied.copied() ? copy.copied : asked() ?? pad.name}</span>
            </button>
            </Show>
            <Show when={!editing()}>
              <Age updatedAt={pad.updated_at} />
              <OpenButton name={pad.name} onOpen={() => open("pointer")} />
            </Show>
            </div>
            <span class="pads-row-meta">{props.homeName(pad)}{pad.visibility === "internal" ? ` · ${copy.internal}` : ""}</span>
          </ShelfRow>
  );
};
