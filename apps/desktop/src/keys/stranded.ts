/** The webview does not focus a clicked button, so a click can leave focus on the body. */
export const strandedFocus = (event: KeyboardEvent, surface?: string): boolean => event.target instanceof Element && !event.isComposing
  && (event.target === document.body || surface !== undefined && event.target.closest(surface) !== null)
  && !event.target.closest("input, textarea, select, [contenteditable], .todo-blocker, .drawer, [role=dialog], [role=alertdialog], [role=menu]")
  && !document.querySelector('.drawer[data-open="true"], [role=dialog], [role=alertdialog], [role=menu]');

export const keepsEscape = (target: EventTarget | null): boolean => target instanceof Element
  && target.closest("input, textarea, [contenteditable], .xterm, .pane-screen, [role=menu], [role=menuitem]") !== null;
