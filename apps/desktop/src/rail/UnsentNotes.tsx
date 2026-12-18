import { Show, createEffect, createSignal } from "solid-js";
import type { Message } from "@contracts/message/Message";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { Popover } from "../ui/Popover";
import { Icon } from "../ink/Icon";
import { copy } from "./copy";

const UNREADABLE = "transcript unreadable";

const TYPED_ONCE = "typed once, never confirmed";

type Action = "retry" | "open" | "none";

const actionFor = (cause: string, retriedTwice: boolean): Action =>
  cause === UNREADABLE
    ? "open"
    : cause === TYPED_ONCE || retriedTwice
      ? "none"
      : "retry";

const lossOf = (
  messages: readonly Message[],
  nameOf: (id: string) => string,
) => {
  const senders = new Map<string, number>();
  let updates = 0;

  for (const message of messages) {
    if (message.from.kind === "agent" || message.from.kind === "user") {
      const name =
        message.from.kind === "user" ? copy.unsentYou : nameOf(message.from.id);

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
  const [unsent, setUnsent] = createSignal<readonly Message[] | null>(null);
  const [loaded, setLoaded] = createSignal(false);
  const [leftOnce, setLeftOnce] = createSignal<string | null>(null);
  const [leftTwice, setLeftTwice] = createSignal(false);
  const cause = () => props.reached.unreachable ?? "";
  const name = () => props.reached.name;

  const nameOf = (id: string) =>
    connected.rail.nodes.find((node) => node.id === id)?.name ?? id;

  const loss = () => lossOf(unsent() ?? [], nameOf);
  const count = () => (unsent() === null ? null : loss().count);
  const action = () => actionFor(cause(), leftTwice());

  const load = () =>
    connected.app
      .rpc("message.list", { to: props.reached.id, status: "pending" })
      .then(
        (all) =>
          setUnsent(all.filter((message) => message.status === "pending")),
        () => setUnsent(null),
      )
      .finally(() => setLoaded(true));

  createEffect(
    () => [props.reached.id, cause()] as const,
    () => {
      void load();
    },
  );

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
      retry: copy.unsentRetryWhy(name()),
      open: copy.unsentOpenWhy(name()),
      none:
        cause() === TYPED_ONCE
          ? copy.unsentTypedOnce(name())
          : copy.unsentRetriedTwice(name()),
    })[action()];

  return (
    <Show when={loaded()}>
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
              class="rail-unreachable"
              aria-label={copy.unsentName(count(), name())}
              onClick={(event: MouseEvent) => {
                event.stopPropagation();
                attributes.onClick?.(event);
              }}
            >
              {copy.unsent(count())}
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
    </Show>
  );
};
