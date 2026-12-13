import { queueFocus } from "../keys/focus";
import { DialogFailure, StatusNote } from "../ink/MountedLine";
import type { ToastQueue } from "../toasts/queue";
import { Dialog } from "../ui/Dialog";
import { Field } from "../ui/Field";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { createFeedbackSession } from "./session";
import "./styles.css";

/** The Send feedback… dialog (U7210b); `session.ts` holds what it asks and sends. */
export const Feedback = (props: { notify: ToastQueue["notify"] }) => {
  const session = createFeedbackSession(props);
  let form: HTMLFormElement | undefined;

  return (
    <Dialog.Root
      open={session.isOpen()}
      initialFocusEl={() => form?.querySelector("textarea") ?? null}
      onOpenChange={({ open }) => {
        if (!open) session.close();
      }}
    >
        <Dialog.Content class="app-dialog-form feedback-form">
          <form
            ref={(element) => {
              form = element;
              queueFocus(() => {
                if (element.isConnected)
                  element
                    .querySelector("textarea")
                    ?.focus({ preventScroll: true });
              });
            }}
            onSubmit={(event) => {
              event.preventDefault();
              void session.send();
            }}
          >
            <Dialog.Title>{copy.title}</Dialog.Title>
            <Field.Root>
              <Field.Label>{copy.line}</Field.Label>
              <Field.Textarea
                rows={4}
                value={session.text()}
                onInput={(event) => session.setText(event.currentTarget.value)}
              />
            </Field.Root>
            <p class="feedback-versions">{session.versions()}</p>
            <DialogFailure report={false} message={session.failure() ?? session.unconfirmed()} notice={!session.failure() && !!session.unconfirmed()} dismiss={() => { session.setFailure(null); session.setUnconfirmed(null); }} />
            <StatusNote text={session.failure() || session.unconfirmed() ? null : session.blocked()} />
            <div class="app-dialog-actions">
              <Dialog.CloseTrigger type="button" data-button="quiet">
                {copy.close}
              </Dialog.CloseTrigger>
              <Tip kind="changing" text={copy.needsText}
                disabled={session.text().trim() !== ""}
              >
                {(trigger) => (
                  <BusyButton
                    {...trigger()}
                    kind="primary"
                    type="submit"
                    busy={session.sending()}
                    disabled={!session.canSend()}
                    busyLabel={copy.sending}
                  >
                    {session.check() === null && session.checkFailure() === null ? copy.checking : copy.send}
                  </BusyButton>
                )}
              </Tip>
            </div>
          </form>
        </Dialog.Content>
    </Dialog.Root>
  );
};
