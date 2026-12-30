import { createMemo, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import type { Draft } from "@contracts/feedback/Draft";
import { plainFailure } from "../app/refusalCopy";
import { registerKeys } from "../keys/registry";
import { requestFeedback } from "../feedbackRequest";
import { FloatingLine } from "../ink/FloatingLine";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { Checkbox } from "../ui/Checkbox";
import { Field } from "../ui/Field";
import { copy } from "./copy";

const UNDO_MS = 8000;

const newest = (draft: Draft) => Math.max(0, ...draft.calls.map(call => call.time), ...draft.notes.map(note => note.time));

const firstLine = (text: string) => text.trim().split("\n")[0] ?? "";

const nextFocus = (section: HTMLElement | undefined, order: readonly string[], leaving: readonly string[], ids: readonly string[]) => {
  const stay = order.filter(id => !leaving.includes(id));
  const next = order.slice(order.findIndex(id => ids.includes(id))).find(id => stay.includes(id)) ?? stay[stay.length - 1];

  return next === undefined ? section : section?.querySelector<HTMLElement>(`[data-draft="${next}"] button[role="checkbox"]`) ?? section;
};

const ReportsBar = (props: { count: number; busy: "drop" | "undo" | "merge" | null; merge: () => void; drop: () => void; clear: () => void }) => <div class="reports-bar" role="group" aria-label={copy.bar}>
  <Show when={props.count > 0}>
    <span class="reports-count">{copy.selected(props.count)}</span>
    <Show when={props.count >= 2}>
      <BusyButton kind="quiet" busy={props.busy === "merge"} busyLabel={copy.merging} onClick={props.merge}>{copy.merge}</BusyButton>
    </Show>
    <BusyButton kind="quiet" busy={props.busy === "drop"} busyLabel={copy.dropping} onClick={props.drop}>{copy.dropN(props.count)}</BusyButton>
    <BusyButton kind="quiet" busyLabel={copy.clear} onClick={props.clear}>{copy.clear}</BusyButton>
  </Show>
</div>;

export const ReportsPane = (props: { agent: string }) => {
  const { app, events } = useConnectedProject();
  const [drafts, setDrafts] = createSignal<readonly Draft[]>([]);
  const [read, setRead] = createSignal(false);
  const [opened, setOpened] = createSignal<string | null>(null);
  const [chosen, setChosen] = createSignal<readonly string[]>([]);
  const [edits, setEdits] = createSignal<Readonly<Record<string, string>>>({});
  const [dropped, setDropped] = createSignal<readonly string[]>([]);
  const [failure, setFailure] = createSignal<string | null>(null);
  let section: HTMLElement | undefined;

  const [busy, setBusy] = createSignal<"drop" | "undo" | "merge" | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const load = async () => {
    try {
      setDrafts(await app.rpc("feedback.drafts", { agent: untrack(() => props.agent) }));
      setRead(true);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setFailure(plainFailure(error));
    }
  };

  void load();
  onCleanup(events.subscribe(event => { if (event.name === "feedback.drafted") void load(); }));
  onCleanup(() => clearTimeout(timer));

  const listed = createMemo(() => drafts().map((draft, index) => ({ draft, index })).sort((a, b) => newest(b.draft) - newest(a.draft) || b.index - a.index).map(each => each.draft));
  const current = () => drafts().find(draft => draft.id === opened());
  const textOf = (draft: Draft) => edits()[draft.id] ?? draft.text;
  const choose = (id: string, on: boolean) => setChosen(each => on ? [...each.filter(other => other !== id), id] : each.filter(other => other !== id));

  const attempt = async (kind: "drop" | "undo" | "merge", work: () => Promise<void>) => {
    setBusy(kind);
    setFailure(null);

    try {
      await work();
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setFailure(plainFailure(error));
    } finally {
      setBusy(null);
    }
  };

  const dropMany = (ids: readonly string[]) => attempt("drop", async () => {
    const gone: string[] = [];
    let failed: Error | undefined;

    for (const id of ids) {
      try {
        await app.rpc("feedback.draftDrop", { draft: id });
        gone.push(id);
      } catch (error) {
        if (!(error instanceof Error)) throw error;

        failed ??= error;
      }
    }

    if (gone.length > 0) {
      const focus = nextFocus(section, untrack(listed).map(draft => draft.id), gone, gone);

      setOpened(null);
      setChosen(each => each.filter(id => !gone.includes(id)));
      setDropped(gone);
      clearTimeout(timer);
      timer = setTimeout(() => setDropped([]), UNDO_MS);
      await load();
      focus?.focus();
    }

    if (failed) throw failed;
  });

  const undo = (ids: readonly string[]) => attempt("undo", async () => {
    const back: string[] = [];

    try {
      for (const id of ids) {
        await app.rpc("feedback.draftRestore", { draft: id });
        back.push(id);
      }
    } catch (error) {
      for (const id of back) await app.rpc("feedback.draftDrop", { draft: id }).catch(() => null);

      throw error;
    }

    clearTimeout(timer);
    setDropped([]);
    await load();
  });

  const clearChosen = () => {
    const focus = nextFocus(section, listed().map(draft => draft.id), [], chosen());

    setChosen([]);
    focus?.focus();
  };

  const typing = (target: EventTarget | null) => target instanceof HTMLElement && (target.isContentEditable || target instanceof HTMLTextAreaElement || (target instanceof HTMLInputElement && target.type !== "checkbox"));

  const armed = (event: KeyboardEvent) => busy() === null && !typing(event.target);

  registerKeys({ kind: "layer", element: () => section, active: () => opened() === null && chosen().length > 0, modal: false }, [
    { chords: ["Backspace"], when: armed, run: event => { event.preventDefault(); void dropMany([...chosen()]); } },
    { chords: ["Escape"], when: armed, run: event => { event.preventDefault(); clearChosen(); } },
  ]);

  const merge = () => attempt("merge", async () => {
    const merged = await app.rpc("feedback.draftMerge", { drafts: [...untrack(chosen)] });

    setChosen([]);
    await load();
    setOpened(merged.id);
  });

  return <section class="reports-pane" tabindex="-1" data-agent={props.agent} ref={element => { section = element; }}>
    <Show when={current()} fallback={<>
      <h2 class="reports-title">{copy.reports}</h2>
      <ReportsBar count={chosen().length} busy={busy()} merge={() => void merge()} drop={() => void dropMany([...chosen()])} clear={clearChosen} />
      <Show when={listed().length > 0} fallback={<Show when={read()}><p class="reports-empty">{copy.noDrafts}</p></Show>}>
        <ul class="reports-list">
          <For each={listed()}>{draft => <li class="reports-row" data-draft={draft.id}>
            <Checkbox checked={chosen().includes(draft.id)} onCheckedChange={on => choose(draft.id, on)}>
              <span class="reports-first">{firstLine(textOf(draft))}</span>
              <span class="reports-counts">{copy.dotted(copy.calls(draft.calls.length), copy.notes(draft.notes.length))}</span>
            </Checkbox>
            <BusyButton kind="row-action" busyLabel={copy.open} onClick={() => setOpened(draft.id)}>{copy.open}</BusyButton>
          </li>}</For>
        </ul>
      </Show>
    </>}>{draft => <>
      <BusyButton class="reports-start" kind="quiet" busyLabel={copy.back} onClick={() => setOpened(null)}>{copy.back}</BusyButton>
      <Field.Root>
        <Field.Label>{copy.reportText}</Field.Label>
        <Field.Textarea rows={4} value={textOf(draft())} onValueChange={text => setEdits(each => ({ ...each, [draft().id]: text }))} />
      </Field.Root>
      <h3 class="reports-head">{copy.callsHead}</h3>
      <ul class="reports-calls">
        <For each={draft().calls}>{call => <li class="reports-call">
          <span class="reports-meta">{copy.stamp(call.time, call.agent, call.engine, call.model)}</span>
          <span class="reports-error">{call.error}</span>
          <code class="reports-input">{call.input}</code>
        </li>}</For>
      </ul>
      <Show when={draft().notes.length > 0}>
        <h3 class="reports-head">{copy.notesHead}</h3>
        <ul class="reports-notes">
          <For each={draft().notes}>{note => <li class="reports-note">
            <span class="reports-meta">{copy.stamp(note.time, note.agent, note.engine, note.model)}</span>
            <span class="reports-text">{note.text}</span>
          </li>}</For>
        </ul>
      </Show>
      <div class="reports-actions">
        <BusyButton kind="primary" busyLabel={copy.sending} disabled={textOf(draft()).trim() === ""} onClick={() => requestFeedback({ kind: "draft", draft: draft().id, text: textOf(draft()) })}>{copy.send}</BusyButton>
        <BusyButton kind="quiet" busy={busy() === "drop"} busyLabel={copy.dropping} onClick={() => void dropMany([draft().id])}>{copy.drop}</BusyButton>
      </div>
    </>}</Show>
    <FloatingLine class={dropped().length > 0 ? "reports-stacked" : undefined} message={failure()} dismiss={() => setFailure(null)} />
    <Show when={dropped().length > 0}>
      <FloatingLine status={copy.droppedN(dropped().length)} action={<BusyButton kind="quiet" busy={busy() === "undo"} busyLabel={copy.undoing} onClick={() => void undo(dropped())}>{copy.undo}</BusyButton>} />
    </Show>
  </section>;
};
