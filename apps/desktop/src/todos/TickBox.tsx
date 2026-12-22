import { copy } from "./copy";
import { createEffect, createMemo, createSignal } from "solid-js";
import type { TodoRow } from "@contracts/todo/TodoRow";
import "./rowButton.styles.css";

export const TickBox = (props: { todo: TodoRow; onToggle: () => Promise<string | null>; motion?: boolean }) => {
  const [pending, setPending] = createSignal(false);
  const [askedFrom, setAskedFrom] = createSignal<boolean | undefined>();
  const shown = () => askedFrom() === props.todo.done ? !props.todo.done : props.todo.done;
  const [boxed, setBoxed] = createSignal(shown);
  const revert = (box: HTMLInputElement) => { box.checked = shown(); setBoxed(shown()); };

  createEffect(createMemo(() => props.todo.done), () => { setPending(false); setAskedFrom(undefined); }, { defer: true });

  return (
    <span class="todo-tick-box">
    <input
      type="checkbox"
      class="todo-tick glyph"
      aria-label={props.todo.done ? copy.reopenTodo(props.todo.title) : copy.completeTodo(props.todo.title)}
      checked={boxed()}
      aria-busy={pending() ? "true" : "false"}
      onChange={(event) => {
        const box = event.currentTarget;

        if (pending()) {
          revert(box);

          return;
        }

        const was = props.todo.done;
        setBoxed(box.checked);
        setPending(true);
        void props.onToggle().then((failure) => {
          if (failure !== null) {
            revert(box);
            setPending(false);
          } else setAskedFrom(was);
        });
      }}
    />
    <svg class="todo-tick-mark" data-checked={String(shown())} data-motion={props.motion ? "play" : undefined} viewBox="0 0 16 16" aria-hidden="true"><path d="M4 8.5 L6.8 11 L12 5.5" pathLength="1" /></svg>
    </span>
  );
};

