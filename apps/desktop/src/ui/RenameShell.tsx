import {
  createEffect,
  createSignal,
  onCleanup,
  onSettled,
  Show,
  useContext,
} from "solid-js";
import { makeEventListener } from "@solid-primitives/event-listener";
import { render } from "@solidjs/web";
import { ReducedMotionContext } from "../app/reducedMotion";
import { Icon } from "../ink/Icon";
import { copy } from "./copy";
import { IconButton } from "./IconButton";
import { durationMs } from "./reorderMotion";
import "./RenameShell.css";

let issued = 0;

const [playing, setPlaying] = createSignal<ReadonlyMap<string, number>>(new Map());

export const playingCount = () => playing().size;

const timers = new Map<string, ReturnType<typeof setTimeout>>();

export const markRenamed = (object: string) => {
  clearTimeout(timers.get(object));
  issued += 1;
  setPlaying(each => new Map(each).set(object, issued));
  timers.set(object, setTimeout(() => {
    timers.delete(object);
    setPlaying(each => new Map([...each].filter(([key]) => key !== object)));
  }));
};

const markHost = (element: () => HTMLElement | undefined, name: string) => {
  let host: HTMLElement | null | undefined;

  onSettled(() => {
    host = element()?.parentElement;
    host?.setAttribute(name, "");
  });

  return () => host?.removeAttribute(name);
};

const Mark = (props: { bind: (element: HTMLElement) => void; end: () => void }) => {
  let mark: HTMLElement | undefined;

  onCleanup(markHost(() => mark, "data-rename-mark"));

  return (
    <span
      class="rename-mark"
      data-renamed=""
      aria-hidden="true"
      ref={(element) => {
        mark = element;
        props.bind(element);
      }}
      onAnimationEnd={() => props.end()}
    />
  );
};

export const RenameMark = (props: { object: string }) => {
  const reduced = useContext(ReducedMotionContext);
  const [shown, setShown] = createSignal(false);
  let layer: HTMLSpanElement | undefined;

  createEffect(
    () => playing().get(props.object),
    (hit) => {
      if (!hit || reduced?.()) return;

      if (layer) {
        layer.style.animation = "none";

        void layer.offsetWidth;
        layer.style.animation = "";
      }

      setShown(true);
    },
  );

  return (
    <Show when={shown()}>
      <Mark bind={element => { layer = element; }} end={() => setShown(false)} />
    </Show>
  );
};

const Check = (props: { shown: boolean; save?: () => void }) => (
  <IconButton
    bare
    class="rename-check"
    tabindex="-1"
    aria-label={copy.save}
    data-shown={String(props.shown)}
    aria-hidden={props.shown ? undefined : "true"}
    inert={!props.shown}
    onPointerDown={(event) => event.preventDefault()}
    onMouseDown={(event) => event.preventDefault()}
    onClick={(event) => {
      event.stopPropagation();
      props.save?.();
    }}
  >
    <Icon name="check" />
  </IconButton>
);

const leave = (box: DOMRect, shown: boolean, doc: Document) => {
  const host = doc.createElement("div");
  host.style.display = "contents";
  doc.body.append(host);

  const dispose = render(
    () => (
      <span
        class="rename-shell"
        data-leaving=""
        aria-hidden="true"
        inert
        style={{
          position: "fixed",
          inset: "auto",
          top: `${box.top}px`,
          left: `${box.left}px`,
          width: `${box.width}px`,
          height: `${box.height}px`,
        }}
      >
        <Check shown={shown} />
      </span>
    ),
    host,
  );

  setTimeout(
    () => {
      dispose();
      host.remove();
    },
    durationMs("--duration-crossfade", doc.documentElement),
  );
};

export const RenameShell = (props: { changed: boolean; save: () => void }) => {
  const reduced = useContext(ReducedMotionContext);
  let shell: HTMLSpanElement | undefined;
  let shown = false;
  let box: DOMRect | undefined;

  const remember = () => {
    if (shell?.isConnected) box = shell.getBoundingClientRect();
  };

  createEffect(
    () => props.changed,
    (changed) => {
      shown = changed;
    },
  );

  for (const type of ["keydown", "pointerdown", "focusout"])
    makeEventListener(document, type, remember, { capture: true });

  const unmarkHost = markHost(() => shell, "data-rename-shell");

  onCleanup(() => {
    if (shell && !reduced?.()) {
      remember();

      if (box) leave(box, shown, shell.ownerDocument);
    }

    unmarkHost();
  });

  return (
    <span
      class="rename-shell"
      data-reduced={reduced?.() ? "" : undefined}
      ref={(element) => {
        shell = element;
        queueMicrotask(remember);
      }}
    >
      <Check shown={props.changed} save={props.save} />
    </span>
  );
};
