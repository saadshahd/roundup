import { For } from "solid-js";
import type { Element } from "@contracts/extension/Element";
import { copy as sharedCopy } from "../sharedCopy";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { Field } from "../ui/Field";
import { copy } from "./copy";

export type Sheet = Extract<Element, { kind: "sheet" }>;

export type Entry = { name: string; label: string };

export const PanelSheet = (props: { sheet: Sheet; entries: readonly Entry[]; edits: Record<string, string>; edit: (name: string, value: string) => void; send: () => void; close: () => void; busy: boolean }) =>
  <Dialog.Root instant open onOpenChange={({ open }) => { if (!open) props.close(); }}>
    <Dialog.Content class="app-dialog-form panel-sheet" onKeyDown={event => { if ((event.metaKey || event.ctrlKey) && event.key === "Enter") { event.preventDefault(); props.send(); } }}>
      <Dialog.Title>{props.sheet.title}</Dialog.Title>
      <form onSubmit={event => { event.preventDefault(); props.send(); }}>
        <For each={props.entries}>{entry =>
          <Field.Root><Field.Label>{entry.label}</Field.Label><Field.Input type="text" value={props.edits[entry.name] ?? ""} onValueChange={value => props.edit(entry.name, value)} /></Field.Root>}</For>
        <div class="app-dialog-actions"><Dialog.CloseTrigger type="button" data-button="quiet">{sharedCopy.cancel}</Dialog.CloseTrigger><BusyButton kind="primary" type="submit" busy={props.busy} busyLabel={copy.sending}>{props.sheet.send.label}</BusyButton></div>
      </form>
    </Dialog.Content>
  </Dialog.Root>;
