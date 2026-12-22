import { captureFocus, returnFocus } from "./focus";
import { KeyHint } from "./KeyHint";
import { copy } from "./copy";
import { createSignal, For, Show } from "solid-js";
import { CHORDS, HELP_KEYS, LEADER, leaderKeys, SHELF_KEYS, CHORD_ROWS, LEADER_ROWS } from "./chords";
import { captureActions, registerKeys } from "./registry";
import { Dialog } from "../ui/Dialog";

const bubbleScopes = new Map(Object.entries(copy.helpBubbleScope));

const rowScopes = new Map(Object.entries(copy.helpRowScope));

const sections = (projectOpen: boolean) => projectOpen ? [
  { title: copy.helpScope.app, rows: CHORD_ROWS.filter(row => !row.inFirstRun && !row.inRail && !row.inTerminals && !row.inShelf && !row.ownsEscape && !row.inEditor) },
  { title: copy.helpScope.leader, rows: LEADER_ROWS.map(row => ({ ...row, keys: leaderKeys(row), what: bubbleScopes.get(row.keys) ?? row.what })) },
  // #3853 adds the Terminal Find owner; until then its menu catalogue entry has no working key to advertise.
  { title: copy.helpScope.terminals, rows: CHORD_ROWS.filter(row => row.inTerminals && row.name !== "terminal.find") },
  { title: copy.helpScope.rail, rows: CHORD_ROWS.filter(row => row.inRail) },
  { title: copy.helpScope.shelf, rows: CHORD_ROWS.filter(row => row.inShelf && !row.inTriage && row.name !== "todo.triage-enter").map(row => ({ ...row, what: rowScopes.get(row.keys) ?? row.what })) },
  { title: copy.helpScope.todos, rows: CHORD_ROWS.filter(row => row.inShelf && row.name === "todo.triage-enter") },
  { title: copy.helpScope.triage, rows: CHORD_ROWS.filter(row => row.inTriage) },
].map(section => section.title === copy.helpScope.todos ? [
  section,
  { title: copy.helpScope.editor, rows: [{ ...CHORDS["terminal.switch"], what: copy.bold }, ...CHORD_ROWS.filter(row => row.inEditor)] },
] : [section]) : [[{ title: copy.helpScope.app, rows: CHORD_ROWS.filter(row => row.inFirstRun || row.what === copy.captureATodo || row.what === copy.settings) }]];

const opensFrom = (target: EventTarget | null): boolean => target instanceof Element
  && !target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), .pane-screen, .xterm, .bubble-body');

export const Help = (props: { projectOpen?: boolean }) => {
  const [open, setOpen] = createSignal(false);
  const [labels, setLabels] = createSignal(new Map<string, string>());
  let panel: HTMLElement | undefined;
  let returnTo: Element | null = null;
  let initialFocus = captureFocus();

  const show = (): void => {
    setLabels(new Map(captureActions(document.activeElement).filter(action => action.name === "agent.new-with-prompt").map(action => [action.keys, action.label])));
    initialFocus = captureFocus(true);
    returnTo = document.activeElement;
    setOpen(true);
  };

  const close = (): void => {
    setOpen(false);

    returnFocus(returnTo);
  };

  registerKeys({ kind: "app" }, [{ action: CHORDS["help.open"], chords: HELP_KEYS, when: press => opensFrom(press.target), capture: focus => ({
    available: () => !open() && !!focus?.isConnected && opensFrom(focus),
    invoke: show,
  }) }]);
  registerKeys({ kind: "layer", element: () => panel, active: open, modal: true }, [
    { chords: [...HELP_KEYS, "Escape"], run: close },
  ]);

  return (
    <Dialog.Root open={open()} onOpenChange={({ open }) => { if (!open) close(); }}
      initialFocusEl={() => panel ?? null}
      finalFocusEl={() => returnTo instanceof HTMLElement && returnTo.isConnected ? returnTo : null}>
      <Dialog.Content class="help" aria-label={copy.help} ref={(element) => {
        panel = element;
        const focus = initialFocus;

        queueMicrotask(() => focus(() => { if (element.isConnected) element.focus({ preventScroll: true }); }));
      }}>
        <For each={sections(props.projectOpen ?? true)}>{group => <div class="help-group">
        <For each={group}>{section => <section class="help-section">
          <h2>{section.title}</h2>
          <For each={section.rows}>{chord => <p class="help-line"><KeyHint keys={chord.keys}>{section.title === copy.helpScope.editor ? chord.what : labels().get(chord.keys) ?? chord.what}</KeyHint></p>}</For>
        </section>}</For>
        </div>}</For>
        <Show when={props.projectOpen ?? true}><section class="help-shelf" aria-label={copy.shelfKeys}>
        <h2>{copy.shelfKeys}</h2>
        <p><KeyHint keys={SHELF_KEYS.adjacent}>{copy.focusThePreviousNextShelfRow}</KeyHint></p>
        <p><KeyHint keys={SHELF_KEYS.toggle}>{copy.toggleTheFocusedShelfRowSelection}</KeyHint></p>
        <p><KeyHint keys={SHELF_KEYS.range}>{copy.selectARangeOfShelfRows}</KeyHint></p>
        <p><KeyHint keys={SHELF_KEYS.cancel}>{copy.deleteSelectedShelfRowsCancelSelection}</KeyHint></p>
        </section></Show>
        <div class="app-dialog-actions"><Dialog.CloseTrigger data-button="quiet">{copy.close}</Dialog.CloseTrigger></div>
      </Dialog.Content>
    </Dialog.Root>
  );
};
