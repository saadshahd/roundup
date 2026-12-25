import { For, Show, createEffect, createSignal } from "solid-js";
import type { Message } from "@contracts/message/Message";
import { plainFailure } from "../app/refusalCopy";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { Popover } from "../ui/Popover";
import { Icon } from "../ink/Icon";
import { copy } from "./copy";
import { UnsentMessage } from "./UnsentMessage";

type Action = "retry" | "open" | "send" | "none";

const actionFor = (cause: string, retriedTwice: boolean): Action =>
  cause === "transcript unreadable"
    ? "open"
    : cause === "waiting on your draft in the receiver's Terminal"
      ? "send"
      : cause === "typed once, never confirmed" || retriedTwice
        ? "none"
        : "retry";

const merged = (pending: readonly Message[], delivered: readonly Message[]) =>
  [
    ...delivered.filter((message) => !pending.some((p) => p.id === message.id)),
    ...pending,
  ].toSorted((a, b) => a.id - b.id);

const unsentRows = async (
  app: ReturnType<typeof useConnectedProject>["app"],
  to: string,
  shown: readonly Message[],
) => {
  const pending = await app.rpc("message.list", { to, status: "pending" }).then(
    (all) => all.filter((message) => message.status === "pending"),
    () => null,
  );

  if (pending === null) return null;

  const left = shown.filter(
    (message) =>
      message.status === "pending" && !pending.some((p) => p.id === message.id),
  );

  const settled = await Promise.all(
    left.map((message) =>
      app.rpc("message.get", { id: message.id }).catch(() => null),
    ),
  );

  return merged(
    pending,
    [...shown, ...settled].filter(
      (message): message is Message => message?.status === "delivered",
    ),
  );
};

const senderOf = (message: Message, nameOf: (id: string) => string) =>
  message.from.kind === "user" ? copy.unsentYou : nameOf(message.from.id);

const lossOf = (
  messages: readonly Message[],
  nameOf: (id: string) => string,
) => {
  const senders = new Map<string, number>();
  let updates = 0;

  for (const message of messages) {
    if (message.from.kind !== "ext") {
      const name = senderOf(message, nameOf);

      senders.set(name, (senders.get(name) ?? 0) + 1);
    } else updates += 1;
  }

  return {
    count: messages.length,
    senders: [...senders].map(([name, n]) => (n > 1 ? `${name} ×${n}` : name)),
    updates,
  };
};

export const UnsentNotes = (props: {
  reached: { id: string; name: string; unreachable?: string };
  onOpen: (id: string) => void;
  onFailure: (message: string) => void;
}) => {
  const connected = useConnectedProject();
  const [rows, setRows] = createSignal<readonly Message[] | null>(null);
  const [leftOnce, setLeftOnce] = createSignal<string | null>(null);
  const [leftTwice, setLeftTwice] = createSignal(false);
  const cause = () => props.reached.unreachable ?? "";
  const name = () => props.reached.name;

  const nameOf = (id: string) =>
    connected.rail.nodes.find((node) => node.id === id)?.name ?? id;

  const unsent = () =>
    rows()?.filter((message) => message.status === "pending") ?? null;

  const loss = () => lossOf(unsent() ?? [], nameOf);
  const count = () => (unsent() === null ? null : loss().count);

  const action = () => actionFor(cause(), leftTwice());

  const load = async () => {
    const to = props.reached.id;

    const next = await unsentRows(
      connected.app,
      to,
      rows()?.filter((message) => message.to === to) ?? [],
    );

    if (props.reached.id === to) setRows(next);
  };

  createEffect(
    () => [props.reached.id, cause()] as const,
    () => {
      void load();
    },
  );

  const sendNow = async (id: number) => {
    try {
      await connected.app.rpc("message.sendNow", { id });
    } catch (error) {
      props.onFailure(
        copy.failed(
          copy.unsentSendNow,
          error instanceof Error ? plainFailure(error) : String(error),
        ),
      );
    }

    await load();
  };

  const retry = async () => {
    const before = cause();
    const failed = await connected.rail.retryDelivery(props.reached.id);

    if (failed !== null)
      return props.onFailure(copy.failed(copy.retryUnreachable(), failed));

    if (props.reached.unreachable !== before) return;

    if (leftOnce() === before) setLeftTwice(true);
    else setLeftOnce(before);
  };

  const markDone = async () => {
    const failed = await connected.rail.dropUnsent(props.reached.id);

    if (failed !== null) props.onFailure(copy.failed(copy.markDone, failed));
  };

  const why = () =>
    ({
      retry: copy.unsentRetryWhy(count(), name()),
      open: copy.unsentOpenWhy(name()),
      send: copy.unsentSendNowWhy,
      none:
        cause() === "typed once, never confirmed"
          ? copy.unsentTypedOnce(name())
          : copy.unsentRetriedTwice(name()),
    })[action()];

  return (
    <Popover.Root
      onOpenChange={({ open }) => {
        if (open) void load();
      }}
    >
      <Popover.Trigger
        render={(attributes) => (
          <button
            {...attributes}
            type="button"
            data-button="quiet"
            class="rail-unreachable rail-message-mark"
            aria-label={copy.unsentName(count(), name())}
            onClick={(event: MouseEvent) => {
              event.stopPropagation();
              attributes.onClick?.(event);
            }}
          >
            <Icon name="send" />
          </button>
        )}
      />
      <Popover.Content
        aria-label={copy.unsentName(count(), name())}
        class="rail-unsent"
      >
        <p>
          {copy.unsentLoss(count(), name(), loss().senders, loss().updates)}
        </p>
        <ul class="rail-unsent-messages">
          <For each={rows() ?? []}>
            {(message) => (
              <UnsentMessage
                message={message}
                from={senderOf(message, nameOf)}
                onSendNow={() => sendNow(message.id)}
              />
            )}
          </For>
        </ul>
        <p class="rail-unsent-why">{why()}</p>
        <div class="rail-unsent-actions">
          <Show when={action() === "retry"}>
            <BusyButton
              kind="quiet"
              busyLabel={copy.retrying}
              aria-label={`${copy.retryUnreachable()} ${name()}`}
              onClick={retry}
            >
              {copy.retryUnreachable()}
            </BusyButton>
          </Show>
          <Show when={action() === "open"}>
            <BusyButton
              kind="quiet"
              busyLabel={copy.opening}
              aria-label={`${copy.openUnreachable()} ${name()}`}
              onClick={() => props.onOpen(props.reached.id)}
            >
              {copy.openUnreachable()}
            </BusyButton>
          </Show>
          <BusyButton
            kind="quiet"
            busyLabel={copy.markingDone}
            aria-label={`${copy.markDone} ${name()}`}
            onClick={markDone}
          >
            <Icon name="check" /> {copy.markDone}
          </BusyButton>
        </div>
      </Popover.Content>
    </Popover.Root>
  );
};
