import { captureFocus, provideFocusTarget } from "../keys/focus";
import { copy } from "./copy";

const promptOf = (text: string): string | null => {
  const trimmed = text.trim();

  return trimmed === "" ? null : trimmed;
};

const fit = (field: HTMLTextAreaElement) => {
  field.style.height = "auto";
  field.style.height = `${field.scrollHeight}px`;
};

export const SpawnPromptField = (props: {
  value: string;
  selection: { start: number; end: number; direction: "forward" | "backward" | "none" } | null;
  onSelection: (selection: { start: number; end: number; direction: "forward" | "backward" | "none" }) => void;
  onInput: (text: string, selection: { start: number; end: number; direction: "forward" | "backward" | "none" }) => void;
  onSubmit: (prompt: string | null) => void;
  onCancel: () => void;
  ref: (field: HTMLTextAreaElement) => void;
}) => {
  let element: HTMLTextAreaElement | undefined;

  provideFocusTarget("spawn.prompt", () => element);

  return (
  <textarea spellcheck="false" autocorrect="off" autocapitalize="off"
    aria-label={copy.task}
    placeholder={copy.taskHint}
    rows={1}
    class="spawn-prompt-field field-frame"
    value={props.value}
    ref={(field) => {
    element = field;
    const focus = captureFocus();
      queueMicrotask(() => {
        focus(() => field.focus());
        const selection = props.selection;
        field.setSelectionRange(selection?.start ?? field.value.length, selection?.end ?? field.value.length, selection?.direction ?? "none");
        fit(field);
      });
      props.ref(field);
    }}
    onInput={(typed) => {
      fit(typed.currentTarget);
      props.onInput(typed.currentTarget.value, { start: typed.currentTarget.selectionStart, end: typed.currentTarget.selectionEnd, direction: typed.currentTarget.selectionDirection });
    }}
    onSelect={(event) => { if (event.currentTarget.isConnected) props.onSelection({ start: event.currentTarget.selectionStart, end: event.currentTarget.selectionEnd, direction: event.currentTarget.selectionDirection }); }}
    onKeyDown={(press) => {
      if (press.key === "Enter" && !press.shiftKey && !press.isComposing) {
        press.preventDefault();
        props.onSubmit(promptOf(press.currentTarget.value));
      } else if (press.key === "Escape") {
        press.preventDefault();
        props.onCancel();
      }
    }}
  />
  );
};
