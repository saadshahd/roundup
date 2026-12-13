import { createEffect, createSignal, For, Show } from "solid-js";
import type { Knock } from "@contracts/share/Knock";
import type { ShareLink } from "@contracts/share/ShareLink";
import { plainFailure } from "../app/refusalCopy";
import { DialogFailure } from "../ink/MountedLine";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { copy } from "./copy";
import "./KnockSheet.css";

const started = new Map<string, ShareLink>();

export const ShareSheet = (props: { workstream: string; onClose: () => void; finalFocus: () => HTMLElement | null }) => {
  const { app } = useConnectedProject();
  const [open, setOpen] = createSignal(true);
  const [link, setLink] = createSignal<ShareLink | null>(null);
  const [people, setPeople] = createSignal<readonly Knock[]>([]);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [closed, setClosed] = createSignal(false);

  let content: HTMLElement | undefined;
  const [removing, setRemoving] = createSignal<string | null>(null);
  const focusDone = () => queueMicrotask(() => content?.querySelector<HTMLElement>(".app-dialog-actions button:last-child")?.focus());

  const close = () => {
    setOpen(false);
    props.onClose();
  };

  const guard = async (run: () => Promise<void>) => {
    try {
      await run();
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setFailure(plainFailure(error));
    }
  };

  createEffect(() => props.workstream, workstream => void guard(async () => {
    const known = started.get(workstream) ?? await app.rpc("share.start", { workstream });

    started.set(workstream, known);
    setLink(known);

    setPeople((await app.rpc("share.knocks", { workstream })).knocks.filter(knock => knock.state === "accepted" && knock.login !== null));
  }));

  const revoke = async (workstream: string) => {
    if (busy()) return;

    setBusy(true);
    await guard(async () => {
      await app.rpc("share.revoke", { workstream });
      started.delete(workstream);
      setClosed(true);
    });
    setBusy(false);
    focusDone();
  };

  const remove = async (workstream: string, login: string) => {
    if (removing() !== null) return;

    setRemoving(login);
    await guard(async () => {
      await app.rpc("share.remove", { workstream, login });
      setPeople(list => list.filter(knock => knock.login !== login));
    });
    setRemoving(null);
    focusDone();
  };

  return <Dialog.Root finalFocusEl={props.finalFocus} open={open()} onOpenChange={({ open }) => { if (!open) close(); }}>
    <Dialog.Content ref={el => { content = el; }} class="app-dialog-form knock-sheet">
      <Dialog.Title>{copy.shareTitle}</Dialog.Title>
      <Show when={link()}>{shared => <Show when={!closed()} fallback={<Dialog.Description>{copy.linkClosed}</Dialog.Description>}>
        <Dialog.Description class="knock-sheet-key"><input class="field-frame knock-sheet-link" readonly aria-label={copy.shareLink} value={shared().address} />{copy.takesKnocksUntil(copy.dateOf.format(shared().expires_at))}</Dialog.Description>
        <Show when={people().length > 0}>
          <ul class="knock-sheet-people" aria-label={copy.people}><For each={people()}>{knock => <li>
            <span>{copy.writer(knock.login ?? "")}</span>
            <BusyButton kind="quiet" type="button" busy={removing() === knock.login} busyLabel={copy.remove} aria-label={copy.removePerson(knock.login ?? "")} onClick={() => void remove(shared().workstream, knock.login ?? "")}>{copy.remove}</BusyButton>
          </li>}</For></ul>
        </Show>
      </Show>}</Show>
      <DialogFailure message={failure()} notice={false} dismiss={() => setFailure(null)} />
      <div class="app-dialog-actions">
        <Show when={link()}>{shared => <Show when={!closed()}><BusyButton kind="quiet" type="button" busy={busy()} busyLabel={copy.revoking} onClick={() => void revoke(shared().workstream)}>{copy.revokeLink}</BusyButton></Show>}</Show>
        <BusyButton kind="primary" type="button" busy={false} busyLabel={copy.done} onClick={close}>{copy.done}</BusyButton>
      </div>
    </Dialog.Content>
  </Dialog.Root>;
};
