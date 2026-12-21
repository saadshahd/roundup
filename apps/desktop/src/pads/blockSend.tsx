import type { PadPickParams } from "@contracts/pad/PadPickParams";
import { render } from "@solidjs/web";
import { createSignal, Show, useContext } from "solid-js";
import { reply } from "../changes/notes";
import { Icon } from "../ink/Icon";
import { ConnectedProjectContext } from "../state/connectedProject";
import { isDoor } from "../state/doorNode";
import { IconButton } from "../ui/IconButton";
import { copy } from "./copy";
import "./blockSend.css";

/** PK10: what the Pad or Todo holding a block is, to word the Message and to find its Home. */
export type BlockSource = { name: string; home: string | null; pad?: true; picks?: readonly { block: string; letter: string }[] | undefined };

/** PK10: the line under a block's controls. */
export type Delivery =
  | { kind: "idle" }
  | { kind: "sending"; to: string }
  | { kind: "sent"; to: string; lead?: string; clear?: { text: string; retry: () => void } }
  | { kind: "failed"; text: string; retry: () => void }
  | { kind: "earlier"; lead: string }
  | { kind: "nobody" };

export type ShowDelivery = (delivery: Delivery) => void;

/** PK10: a block's one send; `text` is the Message without its ` in “<name>”`. */
export type BlockSend = (agent: string | null, text: string, show: ShowDelivery, joint?: string) => void;

/** PK10: a block's delivery line and the setter that drives it; the space is kept when idle (P17.G5). */
export const DeliveryLine = (props: { delivery: Delivery }) => {
  const line = () => {
    const delivery = props.delivery;

    switch (delivery.kind) {
      case "sending": return { text: delivery.to === "" ? copy.sendingPick : copy.sentTo(delivery.to) };
      case "sent": {
        const sent = delivery.lead === undefined ? copy.sentTo(delivery.to) : copy.pickSent(delivery.lead, delivery.to);

        return delivery.clear
          ? { text: `${sent}. ${copy.notCleared(delivery.clear.text)}`, retry: delivery.clear.retry }
          : { text: sent };
      }

      case "failed": return { text: copy.notSent(delivery.text), retry: delivery.retry };
      case "nobody": return { text: copy.notSent(copy.noAgentToSendTo) };
      case "earlier": return { text: copy.pickEarlier(delivery.lead) };
      case "idle": return null;
    }
  };

  return (
    <p class="block-delivery" role="status">
      <Show when={line()}>{(shown) => <>
        {shown().text}
        <Show when={shown().retry}>{(retry) => <IconButton aria-label={copy.retrySend} onClick={() => { retry()(); }}><Icon name="rotate-cw" /></IconButton>}</Show>
      </>}</Show>
    </p>
  );
};

/** PK10: for a block drawn as DOM, the line's node to place, its setter and what removes it. */
export const mountDelivery = () => {
  const [delivery, show] = createSignal<Delivery>({ kind: "idle" });
  const node = document.createElement("div");

  return { node, show, dispose: render(() => <DeliveryLine delivery={delivery()} />, node) };
};

/** PK10: the Door whose Rail name is `agent` when exactly one has it (PK9), else the Door of the source's Home, else none. */
export const useBlockSend = (source: () => BlockSource | undefined): BlockSend => {
  const connected = useContext(ConnectedProjectContext);
  let turn = 0;

  return (agent, text, show, joint) => {
    const wanted = agent?.trim().toLowerCase();
    const doors = (connected?.rail.nodes ?? []).filter(isDoor);
    const named = wanted === undefined ? [] : doors.filter((node) => node.name.trim().toLowerCase() === wanted);
    const door = named.length === 1 ? named[0] : doors.find((node) => node.id === source()?.home);

    if (!connected || !door) {
      show({ kind: "nobody" });

      return;
    }

    const body = copy.sentBody(text, source()?.name ?? "", joint);

    const clear = async (turnAtSend: number) => {
      const owner = source();

      if (!owner?.pad) return;

      const cleared = await reply(() => connected.app.rpc("pad.need", { name: owner.name, kind: null }));

      if (turnAtSend !== turn) return;

      show(cleared.kind === "ok"
        ? { kind: "sent", to: door.name }
        : { kind: "sent", to: door.name, clear: { text: cleared.text, retry: () => void clear(turnAtSend) } });
    };

    const send = async () => {
      const current = ++turn;

      show({ kind: "sending", to: door.name });
      const result = await reply(() => connected.app.rpc("message.send", { to: door.id, kind: "note", body, replyTo: null }));

      if (current !== turn) return;

      if (result.kind !== "ok") {
        show({ kind: "failed", text: result.text, retry: () => void send() });

        return;
      }

      show({ kind: "sent", to: door.name });
      await clear(current);
    };

    void send();
  };
};

export type BlockPick = {
  active: () => boolean;
  recorded: (block: string) => string | null;
  pick: (block: string, letter: string, text: string, show: ShowDelivery, recorded: () => void, only?: string[]) => void;
};

export const useBlockPick = (source: () => BlockSource | undefined): BlockPick | undefined => {
  const connected = useContext(ConnectedProjectContext);
  let turn = 0;

  if (!connected) return undefined;

  const pick = (block: string, letter: string, text: string, show: ShowDelivery, recorded: () => void, only?: string[]) => {
    const owner = source();

    if (!owner?.pad) return;
    const current = ++turn;

    show({ kind: "sending", to: "" });
    const params: PadPickParams = { name: owner.name, block, letter, body: copy.sentBody(text, owner.name, "of") };

    if (only) Object.assign(params, { only });

    void reply(() => connected.app.rpc("pad.pick", params)).then((result) => {
      if (current !== turn) return;

      if (result.kind !== "ok") {
        show({ kind: "failed", text: result.text, retry: () => { pick(block, letter, text, show, recorded, only); } });

        return;
      }

      recorded();
      const failed = result.value.doors.filter((door) => door.error !== undefined);

      if (result.value.doors.length === 0) show({ kind: "nobody" });
      else if (failed.length > 0) {
        show({
          kind: "failed",
          text: failed.map((door) => `${door.name}: ${door.error}`).join("; "),
          retry: () => { pick(block, letter, text, show, recorded, failed.map((door) => door.id)); },
        });
      } else show({ kind: "sent", to: copy.doorNames(result.value.doors.map((door) => door.name)) });
    });
  };

  return {
    active: () => source()?.pad === true,
    recorded: (block) => source()?.picks?.find((record) => record.block === block)?.letter ?? null,
    pick,
  };
};
