import { createEffect, createMemo, createSignal, untrack, type Accessor, type Setter } from "solid-js";
import type { Actor } from "@contracts/Actor";
import { applied, applying } from "../app/pending";
import { failureOf } from "../app/failureOf";
import { EntryRow } from "../ink/EntryRow";
import { createMessageToast } from "../ink/messageToast";
import { failedLabel } from "../ink/failedLabel";
import { registerKeys } from "../keys/registry";
import { todoCreationKeys } from "../shelf/keys";
import { useConnectedProject, useCreation } from "../state/connectedProject";
import { createDraftField } from "../state/draftField";
import { copy } from "./copy";
import { creationSchema, sentFailure } from "./EditableText";

export const createTodoCreation = (inputs: {
  homeExists: (home: string | null) => boolean;
  typing: Accessor<boolean>;
  setTyping: Setter<boolean>;
  createFailure: Accessor<string | null>;
  setCreateFailure: Setter<string | null>;
  setFiled: Setter<number>;
  active: Accessor<boolean>;
  scope: { agent: () => { id: string } | null | undefined };
  selectedWorkstream: Accessor<string | null>;
  plusButton: () => HTMLButtonElement | undefined;
  section: () => HTMLElement | undefined;
}) => {
  const connected = useConnectedProject();
  const { homeExists, typing, setTyping, createFailure, setCreateFailure, setFiled, active, scope, selectedWorkstream, plusButton, section } = inputs;

  const [creationHome, setCreationHome] = createSignal<string | null>(null);
  const [creationOwner, setCreationOwner] = createSignal<string | null>(null);
  const creationTarget = () => ({ surface: "todos", object: "new", recipient: creationHome() });
  const draft = createMemo(() => createDraftField(connected.drafts, creationTarget(), creationSchema));
  const creation = () => draft().draft();

  createEffect(
    () => typing() ? creationTarget() : null,
    target => target === null ? undefined : connected.drafts.editor(target),
  );

  let creationRow: HTMLDivElement | undefined;

  createMessageToast({
    started: true,
    get message() { return typing() && createFailure(); },
    dismiss: () => setCreateFailure(null),
    get content() { return failedLabel(copy.addTodo, createFailure()); },
  });

  registerKeys({ kind: "region", element: () => creationRow }, [{
    chords: ["Enter"],
    when: () => creation()?.status === "unknown" || creation()?.status === "pending",
    run: () => setCreateFailure(copy.draftStatus[creation()?.status ?? "unknown"]),
  }]);

  const retainCreation = (field: HTMLInputElement) => {
    const caret = { start: field.selectionStart ?? 0, end: field.selectionEnd ?? 0, direction: field.selectionDirection ?? "none" };
    const kept = draft().value();

    if (kept.success && kept.output.title === field.value) {
      draft().select(caret);

      return;
    }

    if (field.value === "" && !creation()) return;
    draft().keep({ title: field.value, home: creationHome(), owner: creationOwner() }, caret);
  };

  const create = async (title: string) => {
    setCreateFailure(null);
    const owner: Actor | null = creationOwner() === null ? null : { kind: "agent", id: creationOwner()!, parent: null };
    const home = creationHome();
    const kept = draft();

    if (!homeExists(home)) return;
    const field = document.querySelector<HTMLInputElement>(".todos-tab .entry-field");
    kept.save();
    const sent = await kept.send(() => applying(() => connected.app.rpc("todo.create", owner === null ? { title, body: null, blockers: null } : { title, body: null, blockers: null, owner })));

    if (sent.kind === "skipped") return;

    if (sent.kind === "applied") {
      setFiled(count => count + 1);
      const made = sent.result.id;

      if (home !== null) setCreateFailure(await failureOf(() => applied(() => connected.app.rpc("todo.move", { id: made, home }))));

      return;
    }

    setCreateFailure(sentFailure(sent));
    const restored = kept.value();

    if (field?.isConnected && field.value === "" && draft() === kept && restored.success) field.value = restored.output.title;
  };

  const openField = (home = selectedWorkstream(), owner = scope.agent()?.id ?? null) => {
    setCreateFailure(null);

    if (typing()) {
      document.querySelector<HTMLInputElement>(".todos-tab .entry-field")?.focus();

      return;
    }

    setCreationHome(home);
    setCreationOwner(owner);
    const saved = draft().value();

    if (saved.success) setCreationOwner(saved.output.owner);

    if (creation() && !saved.success) {
      setCreateFailure(copy.draftRetention(connected.project.name, copy.draftSurface("todos"), "invalid"));

      return;
    }

    setTyping(true);
  };

  useCreation("todo", home => {
    setTyping(false);
    openField(home, null);
  });
  todoCreationKeys({ section: section, active, editing: typing, home: selectedWorkstream, owner: () => scope.agent()?.id ?? null, open: openField });

  const field = () => (
    <div class="shelf-list todo-create" ref={element => { creationRow = element; }}>

      <EntryRow
        glyph={<input type="checkbox" class="todo-tick" disabled tabindex={-1} aria-hidden="true" />}
        class="todo-inset"
        label={copy.newTodoTitle}
        placeholder={copy.newTodoPlaceholder}
        initial={untrack(() => {
          const kept = draft().value();

          return { text: kept.success ? kept.output.title : "", selection: creation()?.selection ?? null };
        })}
        onEdit={retainCreation}
        onSubmit={(title) => void create(title)}
        onClose={(reason) => {

          setTyping(false);

          if (reason === "escape") setCreateFailure(null);

          if (reason !== "blur") plusButton()?.focus();
        }}
      />
    </div>
  );

  return { creationHome, creation, openField, field };
};
