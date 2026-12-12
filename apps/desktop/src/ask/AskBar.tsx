import { plainFailure } from "../app/refusalCopy";
import { doorStatus } from "../state/doorNode";
import "../ui/Row.css";
import { Inbox } from "../inbox/Inbox";
import { AskRows } from "./AskRows";
import { closeOntoDoor, watchPlaced } from "./placedToast";
import { restoreText } from "./restoreText";
import { Portal } from "@solidjs/web";
import { Dialog, DialogContent } from "@ui-sdk/solid/dialog";
import { captureFocus, focusTarget, provideFocusTarget, queueFocus } from "../keys/focus";
import { createEffect, createMemo, createSignal, flush, For, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import { createItemFailures } from "../ink/itemFailures";
import { createWritableMemo } from "@solid-primitives/memo";
import * as v from "valibot";
import type { AskSubmission } from "../state/asks";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { dismissable } from "../ink/recovery";
import { DialogFailure, MountedStatus } from "../ink/MountedLine";
import { Line } from "../ink/FailureLine";
import { ASK_CLOSE, ASK_KEYS, CHORDS, chordsOf } from "../keys/chords";
import { modalOpen, modalOutside, registerKeys, type KeyScope } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import { createProjectPick } from "./projectPick";
import { replaceToken } from "../state/askTokens";
import { createAskSlash, isSlashRow, SlashRowView } from "./slashField";
import { createTokenLists } from "./tokenLists";
import { KeyChip } from "../keys/KeyChip";
import { askGuess } from "../state/askGuess";
import { createSuggestions } from "./suggest";
import { createModeList, watchPanelAsks } from "./modeAsks";
import { Mentions } from "../ui/Mentions";
import { KindGlyph } from "../ink/KindGlyph";
import { errorCause, shownKind } from "../ink/FailureLine";
import { selectedRailRow } from "../rail/selectedRow";
import { Tip } from "../ui/Tip";
import { ProjectOverview } from "./Overview";
import { createDeliverables, Deliverables } from "./Deliverables";
import { createCut } from "../ink/Tip";
import "./styles.css";

const optionalViews = ["made"];

/** U504, U6244c: the Ask bar and its rows. Only `⌘/` opens it, over whatever the centre shows; Escape closes it and returns focus. Requested lists show while nothing is selected. */

const followScroll = (field: HTMLTextAreaElement) => {
  const tint = field.previousElementSibling;

  if (tint) tint.scrollTop = field.scrollTop;
};

export const AskBar = () => {
  const connected = useConnectedProject();
  const { asks, rail, daemonExit, drafts } = connected;
  const deliverables = createDeliverables();

  const [opening, setOpening] = createSignal<"over" | null>(null);
  const over = () => opening() === "over";
  const [selected, setSelected] = createSignal<string | null>(null);
  const destination = { surface: "ask", object: "ask-bar", recipient: null };
  const formSchema = v.object({ text: v.string(), workstream: v.optional(v.nullable(v.string())), name: v.optional(v.nullable(v.string())), recovered: v.optional(v.literal(true)) });

  drafts.validate("ask", formSchema);
  drafts.registerRecovery("ask", (draft, facts) => {
    const target = v.safeParse(v.string(), draft.value.workstream);
    const available = !target.success || facts.rail.nodes.some(node => node.kind === "workstream" && node.id === target.output);
    const state = facts.daemonExit() !== null || facts.rail.failure() ? "unverified" : available ? "available" : "unavailable";

    return state;
  });
  const records = () => drafts.list().filter(draft => draft.destination.surface === "ask" && draft.destination.object === "ask-bar" && draft.destination.recipient === null);

  const problem = () => {
    const found = drafts.problem();

    const own = found?.destination?.surface === destination.surface
      && found.destination.object === destination.object && found.destination.recipient === destination.recipient;

    return !connected.drawer.content() && own ? found : null;
  };

  // Recovered edits remain selectable without displacing the ordinary current work.
  const ordinary = () => records().filter(draft => draft.value.recovered !== true).at(-1);

  const current = () => {
    if (selected() !== null) return records().find(draft => draft.revision === selected() && draft.status !== "pending");

    const latest = ordinary();

    return latest?.status === "draft" || latest?.status === "failed" ? latest : undefined;
  };

  const text = () => {
    const value = v.safeParse(v.string(), current()?.value.text);

    return value.success ? value.output : "";
  };

  const setText = (value: string, recipient?: string) => {
    const previous = current();
    const captured = v.safeParse(v.string(), previous?.value.workstream);
    const previousName = v.safeParse(v.string(), previous?.value.name);
    const starts = (text: string, name: string) => text.toLowerCase().startsWith(`@${name.toLowerCase()} `);

    const named = recipient === undefined
      ? rail.nodes.filter(node => node.kind === "workstream" && starts(value, node.name)).sort((a, b) => b.name.length - a.name.length)[0]
      : rail.nodes.find(node => node.kind === "workstream" && node.id === recipient);

    // Newly typed longer names are a new choice; a replacement matching unchanged text is not.
    const keep = recipient === undefined && captured.success && previousName.success && starts(value, previousName.output)
      && !(named && named.name.length > previousName.output.length && !starts(text(), named.name));

    const workstream = keep ? captured.output : named?.id ?? null;
    const name = keep ? previousName.output : named?.name ?? null;

    const recovering = selected() !== null;

    const recovered = previous?.value.recovered === true || (recovering && previous?.revision !== ordinary()?.revision);

    const form = { text: value, workstream, name };

    const retained = drafts.edit(destination, recovered ? { ...form, recovered: true } : form,
      field ? { start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection } : null, "ordinary",
      previous?.revision ?? null);

    if (recovering) setSelected(retained.draft.revision);
  };

  const retainSelection = () => {
    const draft = current();

    if (field?.isConnected) setCaret(field.selectionStart);

    if (!draft || !field?.isConnected) return;
    const selection = { start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection };

    if (JSON.stringify(draft.selection) !== JSON.stringify(selection)) drafts.setSelection(draft.revision, selection);
  };

  const restoreSelection = (element: HTMLTextAreaElement) => {
    field = element;

    // Read once the writes that chose the current draft have settled.
    queueMicrotask(() => {
      const caret = current()?.selection;

      if (element.isConnected && caret) element.setSelectionRange(caret.start, caret.end, caret.direction);
    });
  };

  // P3557c: a refused send belongs to its draft and leaves with it.
  const refusals = createItemFailures<string>(() => records().map(draft => draft.revision));
  const failure = (): string | undefined => records().flatMap(draft => refusals.failure(draft.revision) ?? []).at(-1);
  const [dismissed, setDismissed] = createSignal(false);

  const dismissSend = () => {
    records().forEach(draft => refusals.clear(draft.revision));

    const intake = asks.intakeFailure();

    if (intake) asks.dismiss(intake);
  };

  const sendLine = dismissable(() => problem() ? copy.draftRetention(connected.project.name, copy.draftSurface("ask"), problem()!.cause) : failure() ?? (records().some(draft => draft.status === "unknown") ? null : asks.failure()));

  const dismissSendLine = () => {
    const listed = asks.listFailure() ?? asks.intakeFailure();

    if (problem()) sendLine.dismiss();
    else if (failure() !== undefined) dismissSend();
    else if (listed) asks.dismiss(listed);
    else sendLine.dismiss();
  };

  const [panel, setPanel] = createSignal<HTMLElement>();
  let field: HTMLTextAreaElement | undefined;

  let openingFocus = captureFocus();
  let selectedPane = false;

  provideFocusTarget("ask.input", () => field);

  const initialFocus = () => openingFocus.target(() => {
    if (field) restoreSelection(field);

    return field;
  });

  const finalFocus = () => selectedPane
    ? focusTarget("thread.composer")
      ?? focusTarget("pane.terminal")
      ?? selectedRailRow()
    : null;

  // Requested lists show with nothing selected; the Made list shows over any selection.
  const listed = () => optionalViews.some(connected.hasView) || rail.selected() === null && (connected.hasView("attention") || connected.hasView("workstreams"));

  createEffect(createMemo(over), open => open ? drafts.editor(destination) : undefined);

  asks.load();
  const [treeReady, setTreeReady] = createSignal(false); void rail.settled().then(() => setTreeReady(true));
  const names = createMemo(() => rail.nodes.filter((node) => node.kind === "workstream").map((node) => ({ value: node.id, label: node.name })));
  const { caret, setCaret, workstreams, modeRows, typing, matching, tinted } = createTokenLists({ text, dismissed, names, projects: asks.projects, known: asks.workstreams, modes: createModeList(connected, over), slash: createAskSlash(connected, text, copy.askCommandSource) });
  const suggest = createSuggestions({ text, over, lines: () => asks.entries().map(entry => entry.text), guess: () => askGuess(connected.app), typing, caret, setText, setCaret, field: () => field, retain: retainSelection });

  const [highlighted, setHighlighted] = createWritableMemo<string | null>(previous => {
    const list = matching();

    return list.some((item) => item.value === previous) ? previous : list[0]?.value ?? null;
  }, null);

  const close = (restore: boolean): void => {
    if (untrack(() => optionalViews.some(connected.hasView))) optionalViews.forEach(view => connected.hideView(view));
    selectedPane = !restore;
    setOpening(null);
    setSelected(null);

    if (field?.isConnected) restoreSelection(field);
  };

  createEffect(createMemo(() => over() && panel() !== undefined && modalOutside(panel())), outside => { if (outside) close(false); });

  const open = (): void => {
    if (modalOpen()) return;
    selectedPane = false;
    openingFocus = captureFocus(true);
    setOpening("over");
  };

  watchPlaced(connected, { close, open });
  watchPanelAsks(connected.panels, { open, text, setText, current, drafts, field: () => field, setCaret });

  registerKeys({ kind: "app" }, [{
    action: CHORDS["ask.open"],
    when: () => daemonExit() === null && !over(),
    capture: () => ({ available: () => daemonExit() === null && !over(),
    invoke: open }),
  }]);
  const scope: KeyScope = { kind: "layer", element: panel, active: over, modal: true };

  registerKeys(scope, [
    { chords: untrack(() => chordsOf(CHORDS["ask.open"])), run: (press) => { if (!press.repeat) close(true); } },
    { chords: ASK_CLOSE, when: event => !(event.target instanceof Element && event.target.closest(".app-select-list, [aria-expanded=true]")), run: () => { if (matching().length > 0) setDismissed(true); else close(true); } },
  ]);

  const projectPick = createProjectPick({
    place: value => asks.place(value), projects: asks.projects, text,
    active: () => connected.project.name,
    named: () => v.safeParse(v.string(), current()?.value.workstream).success || tinted().some(segment => segment.mark !== undefined),
  });

  const send = async (): Promise<void> => {
    const value = text();

    if (value.trim() === "") return;

    const draft = current();
    // Read before the submit makes the draft pending and empties the field.
    const placement = projectPick.request();

    if (!draft || !(await drafts.submit(draft.revision))) return;
    records().forEach(each => refusals.clear(each.revision));
    const workstream = v.safeParse(v.string(), draft.value.workstream);
    const request: AskSubmission = { text: value, submission: draft.revision, ...(workstream.success ? { workstream: workstream.output } : placement) };

    projectPick.clear();

    if (workstream.success) closeOntoDoor(connected, workstream.output, () => close(false));

    void asks.send(request).then((outcome) => {
      drafts.settle(draft.revision, outcome.kind === "refused" ? "failed" : outcome.kind);

      if (outcome.kind === "refused") refusals.fail(draft.revision, copy.askNotSent + plainFailure(outcome.error));
    });
  };

  const complete = (value: string): void => {
    const token = typing();
    const pick = token?.sigil === "#" || token?.sigil === "/" ? { name: value, id: undefined } : [...workstreams(), ...modeRows()].flatMap(found => found.value === value ? [{ name: found.label, id: workstreams().includes(found) ? value : undefined }] : [])[0];

    if (!token || !pick) return;
    const written = replaceToken(text(), token, `${token.sigil}${pick.name} `);

    setText(written.text, token.start === 0 && pick.id !== undefined && rail.nodes.some(node => node.id === pick.id) ? pick.id : undefined);
    // The field and the stored selection below read the completed text.
    flush();
    field?.focus({ preventScroll: true });
    field?.setSelectionRange(written.caret, written.caret);
    setCaret(written.caret);
    retainSelection();
  };

  const onKey = (event: KeyboardEvent): void => {
    if (event.key === "Escape" && matching().length > 0) {
      event.preventDefault();
      event.stopPropagation();
      setDismissed(true);

      return;
    }

    if (event.key !== "Enter" || event.shiftKey || event.isComposing) return;

    event.preventDefault();

    const picked = matching().length > 0 ? highlighted() : null;

    if (picked === null) send();
  };

  return (<>
    <Dialog open={over()} modal="trap-focus" closeOnOutsidePress onOpenChange={isOpen => { if (!isOpen) close(true); }}>
      <Portal><DialogContent class="ask-bar" data-mode="over" aria-label={copy.askBarLabel} initialFocus={initialFocus} finalFocus={finalFocus} ref={setPanel}>
        <div class="ask-compose">
        <Mentions.Root inputValue={text()} onDismiss={() => setDismissed(true)} items={matching()} highlightedValue={highlighted()} onHighlightChange={setHighlighted} onSelect={complete}>
          <div class="ask-field"><div class="ask-body"><div class="ask-tint" role="presentation"><For each={tinted()} keyed={false}>{segment => <Show when={segment().mark} fallback={segment().text}>{mark => <mark class="ask-token" data-token={mark()} aria-label={mark() === "project" ? copy.askProjectToken(segment().text.slice(1)) : mark() === "mode" ? copy.askModeToken(segment().text.slice(1)) : mark() === "command" ? copy.askCommandToken(segment().text.slice(1)) : copy.askWorkstreamToken(segment().text.slice(1))}>{segment().text}</mark>}</Show>}</For><Show when={suggest.ghost()}>{rest => <span class="ask-ghost" aria-hidden="true">{rest()}</span>}</Show></div>
          <Mentions.Field class="ask-input" ref={restoreSelection} rows={1} aria-label={copy.askBarLabel} placeholder={suggest.shown() ?? copy.askBarPlaceholder} value={text()} open={matching().length > 0}
            onInput={(event) => { setDismissed(false); suggest.dropGuess(); setText(event.currentTarget.value); setCaret(event.currentTarget.selectionStart); followScroll(event.currentTarget); }} onScroll={(event) => followScroll(event.currentTarget)} onSelect={retainSelection} onKeyUp={retainSelection} onClick={retainSelection} onKey={event => { if (!suggest.takeTab(event, matching().length > 0)) onKey(event); }} /></div><Show when={suggest.shown()}><span class="ask-tab-mark" aria-hidden="true"><KeyChip keys={ASK_KEYS.take} /></span></Show>
          <Show when={projectPick.label()}>{label => <span class="ask-pick">{label()}</span>}</Show></div>
          <Show when={matching().length > 0}><Mentions.List label={typing()?.sigil === "/" ? copy.askCommands : typing()?.sigil === "#" ? copy.askProjectMentions : copy.askMentions} items={matching()} wide={typing()?.sigil === "/"} row={item => {
            if (isSlashRow(item)) return <SlashRowView row={item} word={typing()?.word ?? ""} />;
            const node = () => rail.nodes.find(node => node.id === item.value);

            const parent = () => names().filter(other => other.label === item.label).length > 1
              ? (rail.nodes.find(other => other.id === node()?.parent)?.name ?? connected.project.name) : undefined;

            const start = () => item.label.toLowerCase().indexOf((typing()?.word ?? "").toLowerCase());
            const end = () => start() + (typing()?.word.length ?? 0);

            const [cutRef, cut] = createCut();

            const dismissed = () => node() !== undefined && rail.dismissed(node()!);

            if (typing()?.sigil === "#" || node()?.kind === "extension") return <span class="app-mention-name">{item.label.slice(0, start())}<mark>{item.label.slice(start(), end())}</mark>{item.label.slice(end())}</span>;

            return <><KindGlyph decorative kind={shownKind(doorStatus(node()), dismissed())} /><Tip kind="changing" text={item.label} cut={cut}>{trigger => <span {...trigger({ ref: cutRef })} class="app-mention-name">{item.label.slice(0, start())}<mark>{item.label.slice(start(), end())}</mark>{item.label.slice(end())}</span>}</Tip><Show when={parent()}>{name => <span class="app-mention-parent">{name()}</span>}</Show><Show when={!dismissed()}><Show when={errorCause(doorStatus(node()), false)}>{cause => <Line label={cause()} />}</Show></Show></>;
          }} /></Show>
        </Mentions.Root>
        <DialogFailure message={sendLine.message()} dismiss={dismissSendLine} recover={problem() ? { run: () => drafts.retry(), label: copy.storageRetry } : undefined} />
        <MountedStatus when={records().some(draft => draft.status === "unknown")} class="ask-send-status"><For each={records().filter(draft => draft.status === "unknown").map(draft => draft.revision)}>{revision => {
          const [cause, setCause] = createSignal<string | null>(null);
          const label = () => String(records().find(draft => draft.revision === revision)?.value.text ?? "");

          return <div class="ask-unknown-line">
            <div class="ask-unknown-content">
              <span class="ask-unknown-text">{label()}</span>
              <span data-state="unknown">{cause() ? copy.askUnknown + cause() : copy.askUnknownState}</span>
            </div>
            <BusyButton kind="quiet" busyLabel={copy.checking} aria-label={copy.askCheckAcceptanceLabel(label())} onClick={() => asks.reconcile(revision).then(outcome => {
                drafts.settle(revision, outcome.kind === "refused" ? "failed" : outcome.kind);

                if (outcome.kind === "unknown") setCause(outcome.message);
                else refusals.clear(revision);
              })}>{copy.askCheckAcceptance}</BusyButton>
          </div>;
        }}</For>
        </MountedStatus>
        </div>
        <AskRows keys={scope} onOpened={() => close(false)} onStopped={value => restoreText(value, { text, setText, field: () => field, retain: retainSelection })} />
      </DialogContent></Portal>
    </Dialog>
    <Show when={!over() && listed()}>
      <section class="ask-bar" data-mode="home" role="region" aria-label={copy.askBarLabel}>
        <RequestedViews ready={treeReady()} deliverables={deliverables} />
      </section>
    </Show>
  </>);
};

/** A requested list keeps its selection while another is up: it mounts on the first request and then only hides. */
const OnDemand = (props: { present: boolean; children: JSX.Element }) => {
  const requested = createMemo<boolean>(was => was === true || props.present);

  return <Show when={requested()}><div hidden={!props.present}>{props.children}</div></Show>;
};

/** On-demand lists: Made, the full attention inspection and the Workstreams view (U504). Each closes back to the Ask input. */
const RequestedViews = (props: { ready: boolean; deliverables: ReturnType<typeof createDeliverables> }) => {
  const connected = useConnectedProject();

  // A request made from a Terminal brings the Overview forward first, as the Project menu's Made does.
  createEffect(createMemo(() => connected.hasView("attention") || connected.hasView("made")), requested => { if (requested) connected.rail.select(null); });

  const wanted = (id: string) => connected.hasView(id) && (id === "made" || !connected.hasView("made"));

  const Requested = (own: { id: "attention" | "made"; label: string; children: JSX.Element }) => <OnDemand present={wanted(own.id)}>
    <div class="made-heading"><h2 class="overview-heading">{own.label}</h2><button type="button" data-button="quiet" onClick={() => { connected.hideView(own.id); queueFocus(() => focusTarget("ask.input")?.focus()); }}>{copy.closeView(own.label)}</button></div>
    {own.children}
  </OnDemand>;

  return <>
    <OnDemand present={props.ready && wanted("workstreams")}><ProjectOverview /></OnDemand>
    <Requested id="attention" label={copy.needsYou}><Inbox /></Requested>
    <Requested id="made" label={copy.deliverables}><Deliverables state={props.deliverables} /></Requested>
  </>;
};
