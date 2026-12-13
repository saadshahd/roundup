import { createInlineEdit, definePrimitive } from "@ui-sdk/core";
import { usePart, usePrimitive } from "@ui-sdk/solid/primitive";
import { createContext, createEffect, createMemo, createSignal, createUniqueId, omit, onSettled, untrack, useContext, type Accessor } from "solid-js";
import type { JSX } from "@solidjs/web";
import { captureFocus } from "../keys/focus";
import { withOptions } from "./primitiveOptions";

type SessionOptions = { current?: () => string; commit?: (text: string) => boolean; disabled?: () => boolean };

type SessionState = { editing: string | null };

const defined = definePrimitive({
  name: "editable",
  options: { current: "value", commit: "action", disabled: "value" },
  state: (_options: SessionOptions): SessionState => ({ editing: null }),
  api: context => ({
    edit: createInlineEdit(context, {
      key: "editing",
      value: () => context.options().current?.() ?? "",
      commit: (_id, text) => context.options().commit?.(text) ?? true,
      disabled: () => context.options().disabled?.() ?? false,
    }),
  }),
  slots: slot => ({ root: slot({}) }),
});

const session = withOptions(defined);

type RootProps = {
  class?: string;
  children?: JSX.Element;
  edit?: boolean;
  value?: string;
  defaultValue?: string;
  readOnly?: boolean;
  activationMode?: "keys" | "none";
  submitMode?: "both" | "enter" | "none";
  selectOnFocus?: boolean;
  placeholder?: string;
  translations?: { edit?: string };
  finalFocusEl?: () => HTMLElement | null | undefined;
  onValueChange?: (details: { value: string }) => void;
  onValueCommit?: (details: { value: string }) => void;
  onEditChange?: (details: { edit: boolean }) => void;
};

const optionKeys = ["edit", "value", "defaultValue", "readOnly", "activationMode", "submitMode", "selectOnFocus", "placeholder", "translations", "finalFocusEl", "onValueChange", "onValueCommit", "onEditChange"] as const satisfies readonly (keyof RootProps)[];

type Api = { edit: () => void; cancel: () => void; submit: () => void };

const createEditable = (props: RootProps) => {
  const id = createUniqueId();
  const inputId = `${id}-input`;
  const previewId = `${id}-preview`;
  const controlled = createMemo(() => props.value);
  const [stored, setStored] = createSignal(untrack(() => controlled() ?? props.defaultValue ?? ""));
  const [editing, setEditing] = createSignal(false);
  const text = () => controlled() ?? stored();
  const interactive = () => !props.readOnly;
  const submitMode = () => props.submitMode ?? "both";
  let baseline = "";
  let committed = false;
  let driven = false;
  let forcing = false;
  let ending = false;

  const setText = (next: string) => {
    if (next === untrack(text)) return;

    if (untrack(controlled) === undefined) setStored(next);
    props.onValueChange?.({ value: next });
  };

  const handle = usePrimitive(session, () => ({
    current: () => running() ? baseline : untrack(text),
    commit: (value: string) => {
      if (ending) return true;
      committed = true;
      props.onValueCommit?.({ value });

      return true;
    },
    disabled: () => !interactive() && !forcing,
  }));

  const edit = handle.api.edit;
  const running = (): boolean => handle.state.editing !== null;

  const settle = () => {
    if (!committed) setText(baseline);
    const permission = captureFocus();

    requestAnimationFrame(() => permission(() => {
      if (document.activeElement && document.activeElement !== document.body) return;
      props.finalFocusEl?.()?.focus({ preventScroll: true });
    }));
  };

  onSettled(() => {
    const read = () => setEditing(running());

    read();

    return handle.instance.subscribe(read);
  });

  createEffect(editing, on => {
    const echo = driven;

    driven = false;

    if (!on) settle();

    if (!echo) props.onEditChange?.({ edit: on });
  }, { defer: true });

  createEffect(editing, on => {
    if (!on) return;
    baseline = untrack(text);
    committed = false;
    const field = document.getElementById(inputId);

    if (!(field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement)) return;
    let unbind: (() => void) | undefined;

    const permission = captureFocus();

    let ended = false;

    queueMicrotask(() => permission(() => {
      if (ended) return;
      const kept = document.activeElement === field ? { start: field.selectionStart ?? 0, end: field.selectionEnd ?? 0, direction: field.selectionDirection ?? "none" } : null;

      unbind = edit.bindInput(field);

      if (kept) field.setSelectionRange(kept.start, kept.end, kept.direction);
      else if (untrack(() => props.selectOnFocus) === false) field.setSelectionRange(field.value.length, field.value.length);
    }));

    return () => { ended = true; unbind?.(); };
  });

  createEffect(() => props.edit, wanted => {
    if (wanted === undefined || wanted === running()) return;
    driven = true;
    forcing = true;

    if (wanted) untrack(() => edit.start(id));
    else {
      ending = true;
      edit.end("focus-out");
      ending = false;
    }

    forcing = false;
  });

  const api: Api = {
    edit: () => { edit.start(id); },
    cancel: () => edit.cancel(),
    submit: () => { edit.end("imperative"); },
  };

  const keyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || submitMode() === "none" || (event.key === "Tab" && submitMode() !== "both")) return;
    edit.inputKeydown(event);
  };

  const focusOut = (event: FocusEvent) => {
    if (submitMode() === "both") edit.end("focus-out", event);
    else if (submitMode() === "enter") edit.cancel();
  };

  const activate = {
    keyDown: (event: KeyboardEvent) => { if (props.activationMode !== "none") edit.keydown(event, id); },
    dblClick: (event: MouseEvent) => { if (props.activationMode !== "none") edit.dblclick(event, id); },
  };

  return { handle, inputId, previewId, props, editing, text, setText, interactive, api, keyDown, focusOut, activate, previewText: () => text().trim() === "" ? props.placeholder ?? "" : text() };
};

const EditableContext = createContext<ReturnType<typeof createEditable>>();

const Root = (props: RootProps): JSX.Element => {
  const editable = createEditable(props);
  const rest = omit(props, ...optionKeys);

  const root = () => usePart(editable.handle, "root", undefined, rest, "div");

  return <EditableContext value={editable}>{root()}</EditableContext>;
};

const Context = (props: { children: (api: Accessor<Api>) => JSX.Element }): JSX.Element => {
  const editable = useContext(EditableContext);

  return untrack(() => props.children(() => editable.api));
};

const Area = (props: { style?: JSX.CSSProperties; children?: JSX.Element }): JSX.Element => (
  <div data-slot="editable-area" style={{ display: "inline-grid", ...props.style }}>{props.children}</div>
);

type Attributes = Omit<JSX.HTMLAttributes<HTMLElement>, "ref">;

type PreviewProps = Omit<Attributes, "onDblClick" | "onKeyDown" | "style" | "children"> & {
  style?: JSX.CSSProperties;
  onDblClick?: (event: MouseEvent & { currentTarget: HTMLElement }) => void;
  onKeyDown?: (event: KeyboardEvent & { currentTarget: HTMLElement }) => void;
  asChild?: (attributes: Accessor<Attributes>) => JSX.Element;
};

const Preview = (props: PreviewProps): JSX.Element => {
  const editable = useContext(EditableContext);
  const rest = omit(props, "asChild", "style", "onDblClick", "onKeyDown");

  const attributes = (): Attributes => ({
    "data-slot": "editable-preview",
    id: editable.previewId,
    "aria-label": editable.props.translations?.edit ?? "edit",
    "aria-readonly": editable.interactive() ? undefined : "true",
    children: editable.previewText(),
    tabindex: editable.interactive() ? 0 : undefined,
    ...rest,
    style: {
      "white-space": "pre",
      "grid-area": "1 / 1 / auto / auto",
      overflow: "hidden",
      "text-overflow": "ellipsis",
      visibility: editable.editing() ? "hidden" : undefined,
      ...props.style,
    },
    onKeyDown: event => {
      props.onKeyDown?.(event);

      if (!event.defaultPrevented) editable.activate.keyDown(event);
    },
    onDblClick: event => {
      props.onDblClick?.(event);

      if (!event.defaultPrevented) editable.activate.dblClick(event);
    },
  });

  return <>{props.asChild ? props.asChild(attributes) : <span {...attributes()} />}</>;
};

type InputProps = Omit<JSX.InputHTMLAttributes<HTMLInputElement>, "onInput" | "onKeyDown" | "onFocusOut" | "style"> & {
  style?: JSX.CSSProperties;
  onInput?: (event: InputEvent & { currentTarget: HTMLInputElement; target: HTMLInputElement }) => void;
  onKeyDown?: (event: KeyboardEvent & { currentTarget: HTMLInputElement }) => void;
  onFocusOut?: (event: FocusEvent & { currentTarget: HTMLInputElement }) => void;
  asChild?: (attributes: Accessor<Attributes>) => JSX.Element;
};

const Input = (props: InputProps): JSX.Element => {
  const editable = useContext(EditableContext);
  const rest = omit(props, "asChild", "style", "onInput", "onKeyDown", "onFocusOut");

  const attributes = (): JSX.InputHTMLAttributes<HTMLInputElement> => ({
    "data-slot": "editable-input",
    id: editable.inputId,
    readonly: !editable.interactive(),
    placeholder: editable.props.placeholder,
    size: 1,
    value: editable.text(),
    ...rest,
    style: {
      "grid-area": "1 / 1 / auto / auto",
      visibility: editable.editing() ? undefined : "hidden",
      ...props.style,
    },
    onInput: event => {
      props.onInput?.(event);
      editable.setText(event.currentTarget.value);
    },
    onKeyDown: event => {
      props.onKeyDown?.(event);
      editable.keyDown(event);
    },
    onFocusOut: event => {
      props.onFocusOut?.(event);

      if (!event.defaultPrevented) editable.focusOut(event);
    },
  });

  // SAFETY: an input's attributes differ from the general ones only in the element their handlers name as `currentTarget`; a textarea has the `value` and selection the handlers read.
  const asAttributes = attributes as Accessor<Attributes>;

  return <>{props.asChild ? props.asChild(asAttributes) : <input {...attributes()} class={`field-inline ${props.class ?? ""}`} />}</>;
};

export const Editable = { Root, Context, Area, Preview, Input };
