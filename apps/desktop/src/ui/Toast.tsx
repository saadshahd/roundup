import { activationSource } from "../keys/registry";
import type { ActivationSource } from "../keys/registry";
import { createToaster, Toast, ToastDescription, ToastRegion, ToastTitle } from "@ui-sdk/solid/toast";
import { createSignal, onCleanup, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { requestFeedback } from "../feedbackRequest";
import { Icon } from "../ink/Icon";
import { copy } from "./copy";
import { IconButton } from "./IconButton";
import "./Toast.css";

type Card = { id: string; label?: string; name: JSX.Element; content: JSX.Element; glyph?: JSX.Element; duration?: number | undefined; body?: () => JSX.Element; extra?: boolean; failure?: boolean; type?: "error" | undefined };

type Meta = { glyph: Card["glyph"]; label: Card["label"]; body: Card["body"]; extra: Card["extra"]; failure: Card["failure"]; duration: number; closing: boolean; silent: boolean };

const DURATION = 5000;

// SAFETY: every toast of a createToast store is created by `show` below, which sets `data` to a Meta.
const metaOf = (toast: { data?: unknown }) => toast.data as Meta;

export function createToast(policy: {
  limit: number;
  newestFirst: boolean;
  onActivate?: (id: string, source: ActivationSource) => void;
  onDismiss?: (id: string) => void;
}) {
  const store = createToaster<JSX.Element>({ duration: DURATION });
  const [count, setCount] = createSignal(0, { ownedWrite: true });

  onCleanup(store.subscribe(() => setCount(store.toasts().length)));

  const live = () => store.toasts().filter((toast) => !metaOf(toast).closing);

  const remove = (id?: string) => {
    for (const toast of store.toasts()) if (id === undefined || toast.id === id) metaOf(toast).silent = true;

    store.dismiss(id);
  };

  return {
    store,
    count,
    newestFirst: policy.newestFirst,
    show(card: Card) {
      if (policy.limit <= 0) return;
      const visible = live();

      if (!visible.some((value) => value.id === card.id)) {
        for (const old of visible.filter((value) => !metaOf(value).extra).slice(Math.max(0, policy.limit - 1))) remove(old.id);
      }

      const duration = card.duration ?? DURATION;

      if (!Number.isFinite(duration)) throw new Error("A Toast needs a time");
      const data: Meta = { glyph: card.glyph, label: card.label, body: card.body, extra: card.extra, failure: card.failure, duration, closing: false, silent: false };

      store({ id: card.id, type: card.type ?? "info", priority: "polite", title: card.name, description: card.content, duration, data, onDismiss() {
        data.closing = true;

        if (!data.silent) policy.onDismiss?.(card.id);
      } });
    },
    remove,
    dismiss(id: string) { store.dismiss(id); },
    activate(id: string, source: ActivationSource = "pointer") {
      if (!live().some((value) => value.id === id)) return;
      store.dismiss(id);
      policy.onActivate?.(id, source);
    },
  };
}

export function ToastProvider(props: { toast: ReturnType<typeof createToast>; label: string; expanded?: boolean; more?: JSX.Element }) {
  onCleanup(() => props.toast.remove());

  return <ToastRegion toaster={props.toast.store} side="top" shortcut={null} aria-label={props.label} class="app-toasts" maxVisible={Infinity} expanded={props.expanded ?? false} data-open={props.expanded ? "" : undefined} data-newest-first={props.toast.newestFirst}>
    {(card) => {
      const meta = metaOf(card);

      return <Toast class="app-toast" render={(attrs) => <li {...attrs} tabindex="-1" />} onMouseDown={(event) => event.preventDefault()} onKeyDown={(event) => {
        if (event.key === "Escape") event.stopPropagation();
      }}>
        {(state) => <div class="app-toast-clip">
          <Show when={meta.body} fallback={<button type="button" data-button="quiet" class="app-toast-part app-toast-action" aria-label={meta.label}
            tabindex={!state.expanded && state.index > 0 ? -1 : undefined}
            onClick={(event) => props.toast.activate(card.id, activationSource(event))}>
            <span class="app-toast-glyph" aria-hidden="true">{meta.glyph}</span>
            <ToastTitle render={(attrs) => <span {...attrs} />}>{card.title}</ToastTitle>{" "}
            <ToastDescription render={(attrs) => <span {...attrs} />}>{card.description}</ToastDescription>
          </button>}>{(body) => <div class="app-toast-part app-toast-body">{body()()}</div>}</Show>
          <Show when={card.type === "error" && !meta.body && meta.label}>{label => <IconButton aria-label={copy.report} tooltip={copy.report} below class="app-toast-part" data-report-failure onMouseDown={(event) => event.preventDefault()} onClick={() => requestFeedback({ kind: "error", text: label() })}><Icon name="bug" /></IconButton>}</Show>
          <Show when={state.index === 0}>{props.more}</Show>
          <IconButton icon="close" class="app-toast-part" aria-label={meta.failure ? copy.dismissFailure : copy.close} data-dismiss-failure={meta.failure ? "" : undefined} onMouseDown={(event) => event.preventDefault()} onClick={() => props.toast.dismiss(card.id)}><Icon name="x" /></IconButton>
          <span class="app-toast-bar" aria-hidden="true" style={{ "--toast-time": `${meta.duration}ms`, "animation-play-state": state.hovered ? "paused" : "running" }} />
        </div>}
      </Toast>;
    }}
  </ToastRegion>;
}
