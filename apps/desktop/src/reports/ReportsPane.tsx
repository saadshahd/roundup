import { createMemo, createSignal, For, onCleanup, Show, untrack } from "solid-js";
import type { Draft } from "@contracts/feedback/Draft";
import { plainFailure } from "../app/refusalCopy";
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

export const ReportsPane = (props: { agent: string }) => {
  const { app, events } = useConnectedProject();
  const [drafts, setDrafts] = createSignal<readonly Draft[]>([]);
  const [read, setRead] = createSignal(false);
  const [opened, setOpened] = createSignal<string | null>(null);
  const [chosen, setChosen] = createSignal<readonly string[]>([]);
  const [edits, setEdits] = createSignal<Readonly<Record<string, string>>>({});
  const [dropped, setDropped] = createSignal<string | null>(null);
  const [failure, setFailure] = createSignal<string | null>(null);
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

  const drop = (draft: Draft) => attempt("drop", async () => {
    await app.rpc("feedback.draftDrop", { draft: draft.id });
    setOpened(null);
    setChosen(each => each.filter(id => id !== draft.id));
    setDropped(draft.id);
    clearTimeout(timer);
    timer = setTimeout(() => setDropped(null), UNDO_MS);
    await load();
  });

  const undo = (id: string) => attempt("undo", async () => {
    await app.rpc("feedback.draftRestore", { draft: id });
    clearTimeout(timer);
    setDropped(null);
    await load();
  });

  const merge = () => attempt("merge", async () => {
    const merged = await app.rpc("feedback.draftMerge", { drafts: [...untrack(chosen)] });

    setChosen([]);
    await load();
    setOpened(merged.id);
  });

  return <section class="reports-pane" data-agent={props.agent}>
    <Show when={current()} fallback={<>
      <h2 class="reports-title">{copy.reports}</h2>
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
      <Show when={chosen().length >= 2}>
        <BusyButton class="reports-start" kind="primary" busy={busy() === "merge"} busyLabel={copy.merging} onClick={() => void merge()}>{copy.merge}</BusyButton>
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
        <BusyButton kind="quiet" busy={busy() === "drop"} busyLabel={copy.dropping} onClick={() => void drop(draft())}>{copy.drop}</BusyButton>
      </div>
    </>}</Show>
    <FloatingLine message={failure()} dismiss={() => setFailure(null)} />
    <Show when={failure() === null ? dropped() : null}>{id =>
      <FloatingLine status={copy.dropped} action={<BusyButton kind="quiet" busy={busy() === "undo"} busyLabel={copy.undoing} onClick={() => void undo(id())}>{copy.undo}</BusyButton>} />}
    </Show>
  </section>;
};
