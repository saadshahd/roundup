import {
  For,
  Match,
  Show,
  Switch,
  createEffect,
  createMemo,
  createSignal,
  createStore,
  flush,
  refresh,
} from "solid-js";
import type { Message } from "@contracts/message/Message";
import { clipboardFailure } from "../app/clipboard";
import { plainFailure } from "../app/refusalCopy";
import { useConnectedProject } from "../state/connectedProject";
import { BusyButton } from "../ui/BusyButton";
import { Disclosure } from "../ui/Disclosure";
import { Popover } from "../ui/Popover";
import { Icon } from "../ink/Icon";
import { copy } from "./copy";
import { UnsentMessage } from "./UnsentMessage";

type Need = "text" | "answer" | "conversation" | "write" | "nothing";

const needOf = (cause: string | undefined): Need =>
  cause === undefined
    ? "nothing"
    : cause === "waiting on your draft in the receiver's Terminal"
      ? "text"
      : cause === "typed once, never confirmed"
        ? "answer"
        : cause === "transcript unreadable"
          ? "conversation"
          : "write";

const isUpdate = (message: Message) => message.from.kind === "ext";

const Open = (props: { label: string; onClick: () => void }) => (
  <button type="button" data-button="primary" onClick={() => props.onClick()}>
    {props.label}
  </button>
);

const MessageList = (props: {
  messages: readonly Message[];
  senderOf: (message: Message) => string;
  copyable: boolean;
  onCopyFailure: (error: Error) => void;
}) => {
  const connected = useConnectedProject();

  return (
    <ul class="rail-unsent-messages" data-popover-scroll>
      <For each={props.messages}>
        {(message) => (
          <UnsentMessage
            app={connected.app}
            message={message}
            from={props.senderOf(message)}
            copyable={props.copyable}
            onCopyFailure={props.onCopyFailure}
          />
        )}
      </For>
    </ul>
  );
};

const Line = (props: { text: string; failure: string | null }) => (
  <div class="rail-unsent-line">
    <p data-covered={props.failure === null ? undefined : ""}>{props.text}</p>
    <Show when={props.failure}>{(words) => <p role="alert">{words()}</p>}</Show>
  </div>
);

const DiscardAll = (props: { count: number; onClick: () => Promise<void> }) => (
  <BusyButton
    kind="quiet"
    class="rail-unsent-discard"
    busyLabel={copy.unsentDiscarding}
    onClick={props.onClick}
  >
    <Icon name="trash" /> {copy.unsentDiscard(props.count)}
  </BusyButton>
);

const Card = (props: {
  reached: { id: string; name: string; unreachable?: string };
  pending: readonly Message[];
  load: () => Promise<void>;
  onOpen: (id: string) => void;
}) => {
  const connected = useConnectedProject();
  const dismiss = Popover.dismiss();
  const [failure, setFailure] = createSignal<string | null>(null);
  const [tries, setTries] = createStore({ count: 0 });
  const retries = () => tries.count;
  const name = () => props.reached.name;
  const need = () => needOf(props.reached.unreachable);
  const messages = () => props.pending.filter((each) => !isUpdate(each));

  const unanswered = () =>
    props.pending.filter(
      (each) => each.waiting === "typed once, never confirmed",
    );

  const asked = () => (need() === "answer" ? unanswered() : messages()).length;

  const senderOf = ({ from }: Message) =>
    from.kind === "user"
      ? copy.unsentYou
      : (connected.rail.nodes.find((node) => node.id === from.id)?.name ??
        from.id);

  const act = async (label: string, call: () => Promise<string | null>) => {
    setFailure(null);
    const failed = await call();

    if (failed !== null) setFailure(copy.failed(label, failed));
    await props.load();

    return failed === null;
  };

  const open = () => {
    props.onOpen(props.reached.id);
    dismiss?.();
  };

  const sendNow = async () => {
    const pinned = props.pending.find(
      (each) =>
        each.waiting === "waiting on your draft in the receiver's Terminal",
    );

    return act(copy.unsentSendNow, async () => {
      if (!pinned) return null;

      return connected.app.rpc("message.sendNow", { id: pinned.id }).then(
        // AY38: a Message still held after the press was not sent.
        ({ waiting }) =>
          waiting && waiting !== "typed; waiting for the receiver to start its turn"
            ? copy.unsentNotSent(waiting)
            : null,
        (error) =>
          error instanceof Error ? plainFailure(error) : String(error),
      );
    });
  };

  const retry = async () => {
    const id = props.reached.id;

    return act(copy.unsentTryNow, async () => {
      const failed = await connected.rail.retryDelivery(id);
      setTries((draft) => {
        draft.count += 1;
      });

      return failed;
    });
  };

  const discard = async () => {
    const id = props.reached.id;

    const discarded = await act(copy.unsentDiscard(props.pending.length), () =>
      connected.rail.dropUnsent(id),
    );

    if (discarded) dismiss?.();
  };

  return (
    <>
      <h2>{copy.unsentTitle[need()](asked(), name(), props.pending.length)}</h2>
      <Line
        text={copy.unsentLine[need()](asked(), name(), props.pending.length)}
        failure={failure()}
      />
      <Show when={need() !== "nothing"}>
        <div class="rail-unsent-actions">
          <Switch>
            <Match when={need() === "text"}>
              <Open onClick={open} label={copy.unsentGoToText} />
              <BusyButton
                kind="quiet"
                busyLabel={copy.unsentSending}
                onClick={sendNow}
              >
                {copy.unsentSendNow}
              </BusyButton>
            </Match>
            <Match when={need() === "answer"}>
              <Open onClick={open} label={copy.unsentOpenTerminal} />
              <Show when={unanswered().length === props.pending.length}>
                <BusyButton
                  kind="quiet"
                  busyLabel={copy.unsentClearing}
                  onClick={discard}
                >
                  {copy.unsentArrived(asked())}
                </BusyButton>
              </Show>
            </Match>
            <Match when={need() === "conversation"}>
              <Open onClick={open} label={copy.unsentOpenTerminal} />
            </Match>
            <Match when={need() === "write"}>
              <Show when={retries() > 1}>
                <Open onClick={open} label={copy.unsentOpenTerminal} />
              </Show>
              <BusyButton
                kind={retries() > 1 ? "quiet" : "primary"}
                busyLabel={copy.retrying}
                onClick={retry}
              >
                {copy.unsentTryNow}
              </BusyButton>
            </Match>
          </Switch>
        </div>
        <Disclosure
          class="rail-unsent-waiting"
          label={copy.unsentFrom(
            [...new Set(messages().map(senderOf))],
            messages().length,
            props.pending.length - messages().length,
          )}
          defaultOpen={need() === "answer"}
        >
          <MessageList
            messages={messages()}
            senderOf={senderOf}
            copyable={need() === "answer"}
            onCopyFailure={(error) =>
              setFailure(clipboardFailure("copy", error))
            }
          />
          <Show
            when={
              need() !== "answer" ||
              unanswered().length !== props.pending.length
            }
          >
            <DiscardAll count={props.pending.length} onClick={discard} />
          </Show>
        </Disclosure>
      </Show>
    </>
  );
};

export const UnsentNotes = (props: {
  reached: { id: string; name: string; unreachable?: string };
  onOpen: (id: string) => void;
  onShown: (shown: boolean) => void;
}) => {
  const { app } = useConnectedProject();
  const [pending, setPending] = createSignal<readonly Message[] | null>(null);

  const read = createMemo(() => {
    const { id } = props.reached;

    void props.reached.unreachable;

    return app
      .rpc("message.list", { to: id, status: "pending" })
      .catch(() => null);
  });

  createEffect(read, (next) => {
    if (next !== null) setPending(next);
  });

  const load = async () => {
    await refresh(read);
    flush();
  };

  const label = () =>
    copy.unsentName(pending()?.length ?? null, props.reached.name);

  return (
    <Popover.Root
      onOpenChange={({ open }) => {
        props.onShown(open);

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
            aria-label={label()}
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
        aria-label={label()}
        class="rail-unsent"
        stack
        onClick={(event) => event.stopPropagation()}
      >
        <Card
          reached={props.reached}
          pending={pending() ?? []}
          load={load}
          onOpen={props.onOpen}
        />
      </Popover.Content>
    </Popover.Root>
  );
};
