import { createSignal, onCleanup, Show } from "solid-js";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import type { ShareCopy } from "@contracts/share/ShareCopy";
import { plainFailure } from "../app/refusalCopy";
import { DialogFailure } from "../ink/MountedLine";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { Field } from "../ui/Field";
import { copy } from "./copy";
import { KnockWait } from "./KnockWait";
import { SharedRows } from "./SharedRows";

const POLL_MS = 2000;

const SHARE_LINK = /^\S+\/[A-Za-z0-9]+$/;

const live = (knock: OpenKnock) => knock.state === "proving" || knock.state === "waiting";

/** The address before its first dot names the owner's Mac until the Knock is accepted. */
const ownerOf = (link: string) => link.split("/")[0]?.split(".")[0] ?? link;

/** SH33, SH35: the Guest pastes a Share link, `share.open` starts the Knock, and the same call, asked every 2 seconds, follows it until it is not `proving` or `waiting`. */
export const OpenShareLink = (props: { onClose: () => void; finalFocus: () => HTMLElement | null }) => {
  const { app } = useConnectedProject();
  const [open, setOpen] = createSignal(true);
  const [link, setLink] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [knock, setKnock] = createSignal<OpenKnock | null>(null);
  const [shared, setShared] = createSignal<ShareCopy | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let closed = false;

  onCleanup(() => { closed = true; clearTimeout(timer); });

  const close = () => {
    setOpen(false);
    props.onClose();
  };

  const follow = (next: OpenKnock) => {
    setKnock(next);
    clearTimeout(timer);

    if (next.state === "accepted") {
      void app.rpc("share.copy", { link: next.link }).then(setShared, error => { if (!(error instanceof Error)) throw error; });

      return;
    }

    if (live(next)) timer = setTimeout(() => void poll(next.link), POLL_MS);
  };

  const poll = async (target: string) => {
    try {
      const next = await app.rpc("share.open", { link: target });

      if (!closed) follow(next);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      if (!closed) timer = setTimeout(() => void poll(target), POLL_MS);
    }
  };

  const submit = async () => {
    const pasted = link().trim();

    if (busy()) return;

    if (!SHARE_LINK.test(pasted)) return setFailure(pasted ? copy.notShareLink : copy.noShareLink);

    setBusy(true);

    try {
      follow(await app.rpc("share.open", { link: pasted }));
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setFailure(plainFailure(error));
    } finally { setBusy(false); }
  };

  const withdraw = async (target: string) => follow(await app.rpc("share.withdraw", { link: target }));

  return <Dialog.Root finalFocusEl={props.finalFocus} open={open()} onOpenChange={({ open }) => { if (!open) close(); }}>
    <Dialog.Content class="app-dialog-form">
      <Show when={knock()} keyed fallback={<>
        <Dialog.Title>{copy.openLinkTitle}</Dialog.Title>
        <form onSubmit={event => { event.preventDefault(); void submit(); }}>
          <Field.Root disabled={busy()}><Field.Label>{copy.linkLabel}</Field.Label><Field.Input type="text" value={link()} onInput={event => { setLink(event.currentTarget.value); setFailure(null); }} /></Field.Root>
          <DialogFailure message={failure()} notice={false} dismiss={() => setFailure(null)} />
          <div class="app-dialog-actions"><Dialog.CloseTrigger type="button" data-button="quiet">{copy.closeDialog}</Dialog.CloseTrigger><BusyButton kind="primary" type="submit" busy={busy()} busyLabel={copy.opening}>{copy.openLink}</BusyButton></div>
        </form>
      </>}>
        {current => <>
          <Dialog.Title>{copy.openLinkTitle}</Dialog.Title>
          <Show when={shared()} fallback={<KnockWait knock={current} workstream={copy.aSharedWorkstream} owner={ownerOf(current.link)} onCancel={() => withdraw(current.link)} />}>
            {rows => <SharedRows shared={rows()} login="" now={Date.now()} onOpen={() => {}} />}
          </Show>
          <div class="app-dialog-actions"><Dialog.CloseTrigger type="button" data-button="quiet">{copy.closeDialog}</Dialog.CloseTrigger></div>
        </>}
      </Show>
    </Dialog.Content>
  </Dialog.Root>;
};
