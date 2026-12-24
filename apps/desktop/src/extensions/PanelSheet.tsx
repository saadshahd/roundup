import { createSignal, For, Show } from "solid-js";
import type { Element } from "@contracts/extension/Element";
import type { Panel } from "@contracts/extension/Panel";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { Field } from "../ui/Field";
import { copy } from "./copy";

type Sheet = Extract<Element, { kind: "sheet" }>;

type Entry = { name: string; label: string; lines: boolean; mono: boolean };

export type Pane = { left: number; right: number; top: number };

type Drawn = { panel: Panel; render: string };

export const createSheet = (drawing: () => Drawn | undefined, press: (render: string, id: string, inputs: Record<string, string>) => void) => {
  const [id, setId] = createSignal<string>();
  const [edits, setEdits] = createSignal<Record<string, string>>({});

  const sheetAt = (at: string | undefined): Sheet | undefined => {
    const element = at === undefined ? undefined : drawing()?.panel.elements[at];

    return element?.kind === "sheet" ? element : undefined;
  };

  const inputs = (sheet: Sheet) => sheet.fields.flatMap(field => {
    const element = drawing()?.panel.elements[field];

    return element?.kind === "input" ? [element] : [];
  });

  return {
    edits,
    sheet: () => sheetAt(id()),
    entries: (sheet: Sheet): Entry[] => inputs(sheet).map(({ name, label, value, mono }) => ({ name, label, lines: value?.includes("\n") ?? false, mono: mono ?? false })),
    edit: (name: string, value: string) => setEdits(all => ({ ...all, [name]: value })),
    close: () => setId(undefined),
    open: (at: string) => {
      const sheet = sheetAt(at);

      if (!sheet) return;

      setEdits(Object.fromEntries(inputs(sheet).map(({ name, value }) => [name, value ?? ""])));
      setId(at);
    },
    send: () => {
      const now = drawing();
      const at = id();

      if (!now || at === undefined) return;

      setId(undefined);
      press(now.render, at, edits());
    },
  };
};

export const PanelSheet = (props: { pane: Pane; sheet: Sheet; state: ReturnType<typeof createSheet>; busy: boolean }) => {
  const valueOf = (name: string) => props.state.edits()[name] ?? "";

  return <Dialog.Root instant open onOpenChange={({ open }) => { if (!open) props.state.close(); }}>
    <Dialog.Content class="app-dialog-form panel-sheet" style={{ "--pane-left": `${props.pane.left}px`, "--pane-right": `${props.pane.right}px`, "--pane-top": `${props.pane.top}px` }} onKeyDown={event => { if ((event.metaKey || event.ctrlKey) && event.key === "Enter") { event.preventDefault(); props.state.send(); } }}>
      <Dialog.Title>{props.sheet.title}</Dialog.Title>
      <form onSubmit={event => { event.preventDefault(); props.state.send(); }}>
        <For each={props.state.entries(props.sheet)}>{entry =>
          <Field.Root><Field.Label>{entry.label}</Field.Label><Show when={entry.lines} fallback={<Field.Input class="panel-field" type="text" data-mono={entry.mono ? "" : undefined} value={valueOf(entry.name)} onValueChange={value => props.state.edit(entry.name, value)} />}><Field.Textarea class="panel-field" rows={6} value={valueOf(entry.name)} onValueChange={value => props.state.edit(entry.name, value)} /></Show></Field.Root>}</For>
        <div class="app-dialog-actions"><Dialog.CloseTrigger type="button" data-button="quiet" aria-label={copy.dismiss}>{copy.close}</Dialog.CloseTrigger><BusyButton kind="primary" type="submit" busy={props.busy} busyLabel={copy.sending}>{props.sheet.send.label} <span aria-hidden="true">{copy.send}</span></BusyButton></div>
      </form>
    </Dialog.Content>
  </Dialog.Root>;
};
