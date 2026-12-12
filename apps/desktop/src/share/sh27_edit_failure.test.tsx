import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { copy } from "./copy";
import { EditFailure } from "./EditFailure";

afterEach(cleanup);

it("sh27_a_failed_shared_edit_shows_its_cause_in_place", async () => {
  const writeClipboardText = vi.fn(async (_text: string) => {});
  render(() => (
    <>
      <textarea aria-label="Pad" value="my edit" />
      <EditFailure app={{ writeClipboardText }} mac="saad's Mac" text="my edit" onCopyFailed={() => {}} />
    </>
  ));
  expect(screen.getByRole("status").textContent).toContain(copy.unreachableUnsaved("saad's Mac"));
  expect(screen.getByRole<HTMLTextAreaElement>("textbox").value).toBe("my edit");
  fireEvent.click(screen.getByRole("button", { name: copy.copyText }));
  await waitFor(() => expect(writeClipboardText).toHaveBeenCalledExactlyOnceWith("my edit"));
});
