import { plainFailure } from "../app/refusalCopy";
import { createSignal, For, Show } from "solid-js";
import type { ForkColour } from "@contracts/data/ForkColour";
import type { App, ForkListed } from "../app/seam";
import { DialogFailure } from "../ink/MountedLine";
import { Field } from "../ui/Field";
import { RadioGroup } from "../ui/RadioGroup";
import { markRenamed, RenameMark, RenameShell } from "../ui/RenameShell";
import { forkCopy } from "./copy";

type Editing = "rename" | "recolour" | null;

/** AI7152e: one Fork's row; `Rename` and `Recolour` open their editor under it, and a refusal reads there. */
const ForkRow = (props: { app: App; fork: ForkListed; colours: readonly ForkColour[]; done: () => void | Promise<void> }) => {
  const [editing, setEditing] = createSignal<Editing>(null);
  const [refusal, setRefusal] = createSignal<string | null>(null);
  const toggle = (next: Exclude<Editing, null>) => { setRefusal(null); setEditing(editing() === next ? null : next); };

  const [typed, setTyped] = createSignal<string | null>(null);

  // The check shows exactly when Enter would send a new name (U8132a).
  const sendable = () => {
    const name = (typed() ?? props.fork.name).trim();

    return name !== "" && name !== props.fork.name;
  };

  const run = async (action: Promise<void>, renamed?: string) => {
    try {
      await action;
      setRefusal(null);
      setEditing(null);
      await props.done();

      // The list reloaded under the new name, so the highlight finds the row by it (U8132b).
      if (renamed !== undefined) markRenamed(`fork:${renamed}`);
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      setRefusal(plainFailure(error));
    }
  };

  let input: HTMLInputElement | undefined;

  const send = () => {
    if (input && sendable()) void run(props.app.forkRename(props.fork.path, input.value.trim()), input.value.trim());
  };

  return <li class="fork-row">
    <span class="fork-dot" data-colour={props.fork.colour} role="img" aria-label={props.fork.colour} />
    <span class="fork-name">{props.fork.name}</span>
    <RenameMark object={`fork:${props.fork.name}`} />
    <Show when={props.fork.collides}>{holder => <span class="fork-collides">{forkCopy.collides(holder())}</span>}</Show>
    <span class="fork-actions">
      <button type="button" data-button="quiet" aria-expanded={editing() === "rename" ? "true" : "false"} onClick={() => toggle("rename")}>{forkCopy.rename}</button>
      <button type="button" data-button="quiet" aria-expanded={editing() === "recolour" ? "true" : "false"} onClick={() => toggle("recolour")}>{forkCopy.recolour}</button>
    </span>
    <Show when={editing() === "rename"}>
      <Field.Root class="fork-edit" invalid={refusal() !== null}>
        <Field.Label>{forkCopy.renameField(props.fork.name)}</Field.Label>
        <span class="fork-edit-host">
          <Field.Input class="rename-field" type="text" placeholder={props.fork.name} value={typed() ?? props.fork.name} ref={element => { input = element; queueMicrotask(() => { element.focus(); element.select(); }); }} onValueChange={setTyped} onBlur={event => {
            if (!(event.relatedTarget instanceof Element && event.relatedTarget.closest(".fork-actions"))) setEditing(null);
          }} onKeyDown={event => {
            event.stopPropagation();

            if (event.key === "Enter") { event.preventDefault(); send(); }

            if (event.key === "Escape") { event.preventDefault(); setEditing(null); }
          }} />
          <RenameShell changed={sendable()} save={send} />
        </span>
        <Field.ErrorText>{refusal()}</Field.ErrorText>
      </Field.Root>
    </Show>
    <Show when={editing() === "recolour"}>
      <RadioGroup class="fork-swatches fork-edit" label={forkCopy.recolourField(props.fork.name)} choices={props.colours.map(value => ({ value, label: value }))} value={props.fork.colour} onValueChange={value => { if (value !== props.fork.colour) void run(props.app.forkRecolour(props.fork.path, value)); }} />
      <DialogFailure message={refusal()} dismiss={() => setRefusal(null)} />
    </Show>
  </li>;
};

/** AI7152e: the Forks under `$ROUNDUP_HOME/forks`, each marked when it collides; `free` are the colours no App holds. */
export const ForkList = (props: { app: App; forks: readonly ForkListed[]; free: readonly ForkColour[]; done: () => void | Promise<void> }) => (
  <ul class="fork-list" aria-label={forkCopy.list}>
    <For each={props.forks}>{fork => <ForkRow app={props.app} fork={fork} colours={[fork.colour, ...props.free]} done={props.done} />}</For>
  </ul>
);
