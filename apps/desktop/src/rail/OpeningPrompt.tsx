import { plainFailure } from "../app/refusalCopy";
import type { RailNode } from "@contracts/agent/RailNode";
import { BusyButton } from "../ui/BusyButton";
import { createMemo, createSignal, createEffect } from "solid-js";
import * as v from "valibot";
import { applying } from "../app/pending";
import { copy } from "./copy";
import { useConnectedProject } from "../state/connectedProject";
import { Dialog } from "../ui/Dialog";
import { Field } from "../ui/Field";
import { queueFocus } from "../keys/focus";
import type { RailMenuModel } from "./menu/model";
import { DialogFailure } from "../ink/MountedLine";
import { StateMark } from "../ink/StateMark";
import { createDraftField } from "../state/draftField";

/** A4452c: the row menu captures the Mode Agent independently of the selected Todo scope. */
export const ModePrompt = (props: { restart: () => ReturnType<RailMenuModel["restartMode"]>; id: string; onClose: () => void; finalFocus: () => HTMLElement | null }) => {
  const connected = useConnectedProject();
  const current = createMemo(() => connected.rail.nodes.find((node): node is Extract<RailNode, { kind: "agent" }> => node.kind === "agent" && node.parent === null && node.id === props.id));
  const [open, setOpen] = createSignal(true);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [restarting, setRestarting] = createSignal(false);
  const [restartFailed, setRestartFailed] = createSignal(false);
  const { drafts } = connected;
  const schema = v.strictObject({ text: v.string(), base: v.string() });
  drafts.validate("opening-prompt", schema);
  drafts.registerRecovery("opening-prompt", (draft, facts) => facts.rail.nodes.some(node => node.kind === "agent" && node.parent === null && node.id === draft.destination.object) ? "available" : "unavailable");
  const destination = () => ({ surface: "opening-prompt", object: props.id, recipient: null });
  const field = createDraftField(drafts, destination(), schema);
  const draft = field.draft;
  const text = () => String(draft()?.value.text ?? current()?.mode_prompt ?? "");
  const exists = createMemo(() => current() !== undefined);
  createEffect(exists, kept => { if (kept) return drafts.editor(destination()); });

  const persist = async () => {
    const id = props.id;
    const revision = draft();

    if (!revision || revision.value.text === (current()?.mode_prompt ?? "")) return true;
    const prompt = String(revision.value.text);

    // A blur sends only the owner's own typing; a recovered prompt waits for typing or Restart.
    const sent = await field.send(() => applying(async () => {
      await connected.app.rpc("agent.setModePrompt", prompt.trim() === "" ? { id } : { id, prompt });
      await connected.rail.refresh();
    }));

    if (current()?.id === id && sent.kind !== "skipped") setFailure(sent.kind === "refused" ? plainFailure(sent.error) : sent.kind === "unknown" ? copy.railDraftUnknown(connected.project.name) : null);

    return sent.kind === "applied";
  };

  let saving: Promise<boolean> | null = null;
  const save = () => saving ?? (saving = persist().finally(() => { saving = null; }));

  const restart = async () => {
    if (restarting()) return;
    setRestarting(true);

    try {
      field.save();

      if (!await save()) return;
      const result = await props.restart();

      if (result.kind === "pending") return;
      const failed = "message" in result;
      setRestartFailed(failed);
      setFailure(failed ? result.message : null);

      if (failed) connected.rail.commandFailure.clear();
      else {
        setOpen(false);
        props.onClose();
        queueFocus(() => props.finalFocus()?.focus({ preventScroll: true }));
      }
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      setFailure(plainFailure(error));
    } finally {
      setRestarting(false);
    }
  };

  return <Dialog.Root open={open()} onOpenChange={({ open }) => { if (!open) { props.onClose(); queueFocus(() => props.finalFocus()?.focus({ preventScroll: true })); } }} finalFocusEl={props.finalFocus}>
    <Dialog.Content class="app-dialog-form mode-prompt-dialog">
      <Dialog.Title>{copy.modePromptFor(current()?.name ?? "")}</Dialog.Title>
      <Field.Root class="mode-prompt-field">
        <Field.Textarea aria-label={copy.modePrompt} defaultValue={text()} placeholder={copy.modePromptPlaceholder} spellcheck="false" autocorrect="off" autocapitalize="off" onInput={event => {
          field.keep({ text: event.currentTarget.value, base: String(draft()?.value.base ?? current()?.mode_prompt ?? "") }, null);
        }} onBlur={() => void save()} />
        <Field.HelperText>{copy.modePromptHint}</Field.HelperText>
      </Field.Root>
      <StateMark text={draft() && draft()?.value.base !== (current()?.mode_prompt ?? "") ? copy.modePromptConflict : null} />
      <DialogFailure message={failure()} dismiss={() => setFailure(null)} recover={{ run: () => (restartFailed() ? restart() : save()) }} />
      <div class="app-dialog-actions">
        <BusyButton kind="quiet" class="word" busyLabel={copy.restarting} busy={restarting()} onClick={restart}>{copy.restart}</BusyButton>
        <Dialog.CloseTrigger data-button="quiet" class="word">{copy.close}</Dialog.CloseTrigger>
      </div>
  </Dialog.Content></Dialog.Root>;
};
