/** ui-sdk's checkbox and switch are buttons that state `aria-checked`, with no `checked` property. */
export const isChecked = (control: HTMLElement): boolean => control.getAttribute("aria-checked") === "true";
