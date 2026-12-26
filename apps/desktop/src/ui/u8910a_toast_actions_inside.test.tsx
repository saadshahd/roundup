import { cleanup, render, screen } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { MessageBody } from "../ink/messageToast";
import { createToast, ToastProvider } from "./Toast";

afterEach(cleanup);

it("u8910a_a_failure_toast_holds_its_message_and_actions_in_one_card", async () => {
  const toast = createToast({ limit: 3, newestFirst: true });
  render(() => <ToastProvider toast={toast} label="Updates" />);
  toast.show({ id: "one", name: "Failure", content: "", type: "error", failure: true, body: () => <MessageBody message={"Could not save saved work; ".repeat(8)} recover={{ label: "Retry saving", run: () => {} }} /> });
  const retry = await screen.findByRole("button", { name: "Retry saving" });
  const card = document.querySelector('[data-slot="toast"]');

  for (const button of [retry, screen.getByRole("button", { name: "Dismiss" })]) expect(card?.contains(button)).toBe(true);
});
