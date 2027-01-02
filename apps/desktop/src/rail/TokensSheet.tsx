import { createEffect, createSignal, For, Show } from "solid-js";
import type { WorkstreamTokens } from "@contracts/tokens/WorkstreamTokens";
import { plainFailure } from "../app/refusalCopy";
import { DialogFailure } from "../ink/MountedLine";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { Dialog } from "../ui/Dialog";
import { copy } from "./copy";
import "../share/KnockSheet.css";

export const countOf = (tokens: number): string => {
  if (tokens >= 1_000_000) return `${+(tokens / 1_000_000).toFixed(1)}M`;

  if (tokens >= 1_000) return `${+(tokens / 1_000).toFixed(tokens < 10_000 ? 1 : 0)}k`;

  return String(tokens);
};

const amount = (tokens: number | null, atLeast = false): string =>
  tokens === null ? copy.tokensUnknown : atLeast ? copy.tokensAtLeast(countOf(tokens)) : countOf(tokens);

export const TokensSheet = (props: { workstream: string; onClose: () => void; finalFocus: () => HTMLElement | null }) => {
  const { app } = useConnectedProject();
  const [open, setOpen] = createSignal(true);
  const [read, setRead] = createSignal<WorkstreamTokens | null>(null);
  const [failure, setFailure] = createSignal<string | null>(null);

  const load = async () => {
    try {
      setRead(await app.rpc("rail.tokens", { workstream: props.workstream }));
      setFailure(null);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      setRead(null);
      setFailure(plainFailure(error));
    }
  };

  createEffect(() => props.workstream, () => void load());

  const close = () => {
    setOpen(false);
    props.onClose();
  };

  return <Dialog.Root finalFocusEl={props.finalFocus} open={open()} onOpenChange={({ open }) => { if (!open) close(); }}>
    <Dialog.Content class="app-dialog-form knock-sheet">
      <Dialog.Title>{copy.tokensMenu}</Dialog.Title>
      <Show when={read()}>{tokens => <>
        <dl class="tokens-sheet" aria-label={copy.tokensMenu}>
          <dt>{copy.tokensMenu}</dt><dd>{amount(tokens().total, tokens().at_least)}</dd>
          <dt>{copy.tokensDoor}</dt><dd>{amount(tokens().door)}</dd>
          <dt>{copy.tokensAgents(tokens().agents.count)}</dt><dd>{amount(tokens().agents.tokens)}</dd>
        </dl>
        <ul class="tokens-sheet" aria-label={copy.tokensLimits}>
          <For each={tokens().engines}>{engine => <For each={engine.limits}>{limit => <li>
            <span>{copy.tokensLimitName(engine.label, limit.label)}</span>
            <span class="tokens-sheet-value">{limit.share === null ? amount(engine.tokens) : copy.tokensShare(limit.share)}</span>
          </li>}</For>}</For>
        </ul>
        <Dialog.Description>{copy.tokensNote}</Dialog.Description>
      </>}</Show>
      <DialogFailure message={failure()} notice={false} dismiss={() => setFailure(null)} />
      <div class="app-dialog-actions">
        <BusyButton kind="quiet" type="button" busy={false} busyLabel={copy.tokensRefresh} onClick={() => void load()}>{copy.tokensRefresh}</BusyButton>
        <BusyButton kind="primary" type="button" busy={false} busyLabel={copy.done} onClick={close}>{copy.done}</BusyButton>
      </div>
    </Dialog.Content>
  </Dialog.Root>;
};
