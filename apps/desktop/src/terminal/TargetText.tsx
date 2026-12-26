import { createMemo, createSignal, For, Show, useContext } from "solid-js";
import { useConnectedProject } from "../state/connectedProject";
import { createMessageToast, ToastQueueContext } from "../ink/messageToast";
import { copy } from "./copy";
import { findTargets, openPrinted, type Printed } from "./links";
import { pathCheckFor } from "./pathCheck";
import "./styles.css";

export const TargetText = (props: { text: string; base: string; objectLinks?: boolean}) => {
  const { app, project } = useConnectedProject();
  const check = pathCheckFor(app);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [missing, setMissing] = createSignal(new Set<string>());
  const [there, setThere] = createSignal(new Set<string>());

  if (useContext(ToastQueueContext)) createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  const pieces = createMemo(() => {
    const pieces: { text: string; printed?: Printed }[] = [];
    let end = 0;

    for (const found of findTargets(props.text, props.objectLinks)) {
      pieces.push({ text: props.text.slice(end, found.start) });
      pieces.push({ text: props.text.slice(found.start, found.end), printed: found.printed });
      end = found.end;
    }

    pieces.push({ text: props.text.slice(end) });

    return pieces;
  });

  const bases = () => [props.base, project.path];
  const keyOf = (piece: { text: string }) => piece.text;

  const mark = (set: typeof setMissing, key: string, on: boolean) => set(current => {
    if (current.has(key) === on) return current;

    const next = new Set(current);

    if (on) next.add(key);
    else next.delete(key);

    return next;
  });

  const look = (printed: Printed, key: string) => {
    if (printed.kind !== "path") return;

    void check.ask(printed, bases()).then(exists => {
      mark(setMissing, key, !exists);
      mark(setThere, key, exists);
    });
  };

  const open = async (printed: Printed) => {
    const result = await openPrinted((target) => app.openTarget(target), printed, bases());

    if (result === null) setFailure(null);
    else {
      console.warn(copy.linkNotOpened(result));
      setFailure(result);
    }
  };

  const printedUrl = (printed: Printed) => printed.kind === "url" ? printed.url : undefined;
  const hrefOf = (printed: Printed) => printed.kind === "url" ? printed.url : printed.path;

  return <><For each={pieces()}>{piece => <Show when={piece.printed} fallback={piece.text}>{printed => <Show when={printed().kind === "path" && missing().has(keyOf(piece))} fallback={
    <a data-native-link={props.objectLinks && /^roundup:/i.test(printedUrl(printed()) ?? "") ? project.path : undefined} class="target-link"
      data-unchecked={printed().kind === "path" && !there().has(keyOf(piece)) ? "" : undefined}
      href={hrefOf(printed())}
      onPointerEnter={() => look(printed(), keyOf(piece))} onFocus={() => look(printed(), keyOf(piece))}
      onClick={event => { event.preventDefault(); event.stopPropagation(); void open(printed()); }}
      onKeyDown={event => event.stopPropagation()}>{piece.text}</a>
  }>
    <span class="target-missing" tabindex={0} onPointerEnter={() => look(printed(), keyOf(piece))} onFocus={() => look(printed(), keyOf(piece))}>{piece.text}</span>
  </Show>}</Show>}</For></>;
};
