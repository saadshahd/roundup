import { createSignal, For, Show } from "solid-js";
import { Dialog } from "../ui/Dialog";
import { Field } from "../ui/Field";
import { DialogFailure } from "../ink/MountedLine";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { Icon } from "../ink/Icon";

export type AddOutcome = { added: true } | { failure: string } | { missing: true };

export type InstallOutcome = { version: string } | { failure: string };

type Offer = { step: "offer" } | { step: "installing" } | { step: "installed"; version: string } | { step: "failed"; text: string };

const offerText = (host: string, offer: Offer): string => {
  if (offer.step === "installed") return offer.version;

  return offer.step === "failed" ? offer.text : copy.installingCoreOn(host);
};

export const AddMachineDialog = (props: {
  open: boolean;
  hosts: readonly string[];
  add: (name: string, host?: boolean) => Promise<AddOutcome>;
  install: (name: string) => Promise<InstallOutcome>;
  close: () => void;
  finalFocus: () => HTMLElement | null;
}) => {
  const [typed, setTyped] = createSignal("");
  const [failure, setFailure] = createSignal<string | null>(null);

  const [offers, setOffers] = createSignal<Readonly<Record<string, Offer>>>({});
  const setOffer = (host: string, offer: Offer | null) => setOffers(({ [host]: _, ...rest }) => offer === null ? rest : { ...rest, [host]: offer });

  const finish = (outcome: AddOutcome, host: string) => {
    if ("added" in outcome) {
      setTyped("");
      props.close();
    } else if ("missing" in outcome) {
      setOffer(host, { step: "offer" });
    } else {
      setFailure(outcome.failure);
    }
  };

  const submit = async (name: string, host = false) => {
    if (name.trim() === "") return;

    const outcome = await props.add(name.trim(), host);

    setFailure(null);
    finish(outcome, name.trim());
  };

  const install = async (host: string) => {
    if (offers()[host]?.step === "installing") return;

    setOffer(host, { step: "installing" });

    const outcome = await props.install(host);

    if ("failure" in outcome) {
      setOffer(host, { step: "failed", text: outcome.failure });

      return;
    }

    setOffer(host, { step: "installed", version: outcome.version });

    const added = await props.add(host, false);

    if ("added" in added) {
      setOffer(host, null);
      finish(added, host);
    } else {
      setOffer(host, { step: "failed", text: "failure" in added ? added.failure : copy.coreNotOnPath(host) });
    }
  };

  return <Dialog.Root open={props.open} finalFocusEl={props.finalFocus} onOpenChange={details => { if (!details.open) { setFailure(null); setOffers({}); props.close(); } }}>
    <Dialog.Content class="app-dialog-form add-machine">
      <Dialog.Title>{copy.addMachine}</Dialog.Title>
      <Dialog.Description>{copy.addMachineIntro}</Dialog.Description>
      <Show when={props.hosts.length > 0}>
        <section class="add-machine-hosts" aria-label={copy.sshConfigHosts}>
          <h3 class="settings-caption">{copy.sshConfigHosts}</h3>
          <ul class="settings-rows">
            <For each={props.hosts}>{host => <li class="add-machine-host">
              <span class="settings-machine-name">{host}</span>
              <Show when={offers()[host]} fallback={<BusyButton kind="quiet" busyLabel={copy.adding} aria-label={copy.addHostLabel(host)} onClick={() => submit(host, true)}>{copy.add}</BusyButton>}>{offer =>
                <>
                  <Show when={offer().step !== "installed"}>
                    <div class="add-machine-offer-actions">
                      <BusyButton kind="primary" busy={offer().step === "installing"} busyLabel={copy.installingCore} onClick={() => install(host)}>{offer().step === "failed" ? copy.retry : copy.installCore}</BusyButton>
                      <button type="button" data-button="quiet" disabled={offer().step === "installing"} onClick={() => setOffer(host, null)}>{copy.cancel}</button>
                    </div>
                  </Show>
                  <div class="add-machine-offer">
                    <Show when={offer().step === "offer"} fallback={<p class={["settings-hint", { ink: offer().step === "failed", "add-machine-offer-failed": offer().step === "failed" }]} data-kind={offer().step === "failed" ? "error" : undefined} role="status">{offer().step === "failed" ? <Icon name="x" /> : null}{offerText(host, offer())}</p>}>
                      <p class="settings-hint">{copy.coreNotInstalled(host)}</p>
                      <pre class="add-machine-command"><code>{copy.installCoreCommand}</code></pre>
                      <p class="settings-hint">{copy.installThenPath}</p>
                    </Show>
                  </div>
                </>
              }</Show>
            </li>}</For>
          </ul>
        </section>
      </Show>
      <form class="add-machine-typed" onSubmit={event => { event.preventDefault(); void submit(typed()); }}>
        <Field.Root invalid={failure() !== null}>
          <Field.Label>{copy.typeSshTarget}</Field.Label>
          <div class="add-machine-entry">
            <Field.Input value={typed()} placeholder={copy.sshTargetPlaceholder} spellcheck={false} autocorrect="off" autocapitalize="off" aria-label={copy.sshTargetLabel} onValueChange={value => setTyped(value)} />
            <BusyButton kind={Object.keys(offers()).length > 0 ? "quiet" : "primary"} type="submit" busyLabel={copy.adding} onClick={event => {
              event.preventDefault();

              return submit(typed());
            }}>{copy.add}</BusyButton>
          </div>
          <Field.HelperText>{copy.sshTargetHint}</Field.HelperText>
        </Field.Root>
      </form>
      <DialogFailure message={failure()} dismiss={() => setFailure(null)} />
      <div class="app-dialog-actions">
        <Dialog.CloseTrigger data-button="quiet">{copy.close}</Dialog.CloseTrigger>
      </div>
    </Dialog.Content>
  </Dialog.Root>;
};
