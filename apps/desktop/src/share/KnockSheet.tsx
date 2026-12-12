import { createEffect, createSignal, For, Show } from "solid-js";
import type { Knock } from "@contracts/share/Knock";
import { plainFailure } from "../app/refusalCopy";
import { DialogFailure } from "../ink/MountedLine";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { copy } from "./copy";
import "./KnockSheet.css";

type Waiting = Knock & { login: string; words: string[] };

const isWaiting = (knock: Knock): knock is Waiting => knock.state === "waiting" && knock.login !== null && knock.words !== null;

/** SH21: the one answer form roundup draws. Accept and Deny are the only senders of `share.accept` and `share.deny`; the sheet shows a Knock only while it is `waiting`. */
export const KnockSheet = (props: { workstream: string; name: string; onClose: () => void; finalFocus: () => HTMLElement | null }) => {
  const { app } = useConnectedProject();
  const [open, setOpen] = createSignal(true);
  const [busy, setBusy] = createSignal<"accept" | "deny" | null>(null);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [knocks, setKnocks] = createSignal<readonly Knock[] | null>(null);

  createEffect(() => props.workstream, workstream => {
    void (async () => {
      try {
        setKnocks((await app.rpc("share.knocks", { workstream })).knocks);
      } catch (error) {
        if (!(error instanceof Error)) throw error;

        setKnocks([]);
      }
    })();
  });

  const waiting = (): Waiting | undefined => knocks()?.find(isWaiting);

  const close = () => {
    setOpen(false);
    props.onClose();
  };

  createEffect(() => knocks() !== null && !waiting(), empty => { if (empty) close(); });

  const decide = async (method: "share.accept" | "share.deny", knock: Waiting) => {
    if (busy()) return;

    setBusy(method === "share.accept" ? "accept" : "deny");

    try {
      await app.rpc(method, { knock: knock.id });
      close();
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setFailure(plainFailure(error));
      setBusy(null);
    }
  };

  return <Show when={waiting()} keyed>{knock => <Dialog.Root finalFocusEl={props.finalFocus} open={open()} onOpenChange={({ open }) => { if (!open) close(); }}>
    <Dialog.Content class="app-dialog-form knock-sheet">
      <div class="knock-sheet-who">
        <Dialog.Title>@{knock.login}{copy.wantsToJoin}<b class="knock-sheet-name">{props.name}</b></Dialog.Title>
        <a class="knock-sheet-profile" href={copy.profileUrl(knock.login)} target="_blank" rel="noreferrer">{copy.profile(knock.login)}</a>
      </div>
      <Show when={knock.fingerprint}>{fingerprint => <p class="knock-sheet-key">{copy.keyLead}<code>{fingerprint()}</code></p>}</Show>
      <Dialog.Description class="knock-sheet-compare">{copy.compare(knock.login)}</Dialog.Description>
      <ol class="knock-words" aria-label={copy.wordsLabel}><For each={knock.words}>{word => <li>{word}</li>}</For></ol>
      <DialogFailure message={failure()} notice={false} dismiss={() => setFailure(null)} />
      <div class="app-dialog-actions">
        <BusyButton kind="quiet" type="button" busy={busy() === "deny"} disabled={busy() !== null} busyLabel={copy.denying} onClick={() => void decide("share.deny", knock)}>{copy.deny}</BusyButton>
        <BusyButton kind="primary" type="button" busy={busy() === "accept"} disabled={busy() !== null} busyLabel={copy.accepting} onClick={() => void decide("share.accept", knock)}>{copy.accept}</BusyButton>
      </div>
    </Dialog.Content>
  </Dialog.Root>}</Show>;
};
