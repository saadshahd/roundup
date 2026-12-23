import { flush } from "solid-js";

export const restoreText = (value: string, field: { text: () => string; setText: (value: string) => void; field: () => HTMLTextAreaElement | undefined; retain: () => void }): void => {
  if (field.text() !== "") return;

  field.setText(value);
  flush();
  field.field()?.focus({ preventScroll: true });
  field.field()?.setSelectionRange(value.length, value.length);
  field.retain();
};
