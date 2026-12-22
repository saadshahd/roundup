import { cleanup, render, screen, waitFor } from "@solidjs/testing-library";
import { Editor, EditorStatus } from "@milkdown/kit/core";
import { afterEach, expect, it, vi } from "vitest";
import PadRichEditor from "./PadRichEditor";
import { ToastHost } from "../testing/toastHost";
import { notices } from "../testing/notices";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it("u67_a_failed_editor_reports_creation_failure_without_destroying", async () => {
  const editor = Editor.make();
  vi.spyOn(Editor, "make").mockReturnValue(editor);
  const create = vi.spyOn(editor, "create").mockRejectedValue(new Error("Editor could not open"));
  const destroy = vi.spyOn(editor, "destroy");
  const view = render(() => <ToastHost><PadRichEditor text="" readonly={false} onChange={vi.fn()} onText={vi.fn()} onBlur={vi.fn()} onReady={vi.fn()} /></ToastHost>);

  await waitFor(() => expect(notices("alert")).not.toHaveLength(0));
  expect(create).toHaveBeenCalledTimes(2);
  view.unmount();
  expect(destroy).not.toHaveBeenCalled();
});

it("u6249d_an_editor_that_opens_on_the_second_mount_shows_no_failure", async () => {
  const editor = Editor.make();
  vi.spyOn(Editor, "make").mockReturnValue(editor);
  vi.spyOn(editor, "create").mockRejectedValueOnce(new Error("Editor could not open"));
  const onReady = vi.fn();
  const view = render(() => <ToastHost><PadRichEditor text="# Heading" readonly={false} onChange={vi.fn()} onText={vi.fn()} onBlur={vi.fn()} onReady={onReady} /></ToastHost>);

  try {
    await waitFor(() => expect(onReady).toHaveBeenCalledTimes(1));
    expect(notices("alert")).toHaveLength(0);
  } finally {
    view.unmount();
  }
});

it.each([false, true])("u67_unmount_disposes_the_editor_without_a_retry_timer_ready_%s", async (ready) => {
  const editor = Editor.make();
  vi.spyOn(Editor, "make").mockReturnValue(editor);
  const create = vi.spyOn(editor, "create");
  const destroy = vi.spyOn(editor, "destroy");
  const onReady = vi.fn();
  const view = render(() => <ToastHost><PadRichEditor text="# Heading" readonly={false} onChange={vi.fn()} onText={vi.fn()} onBlur={vi.fn()} onReady={onReady} /></ToastHost>);

  try {
    if (ready) await create.mock.results[0]?.value;

    view.unmount();
    await create.mock.results[0]?.value;

    expect(editor.status).not.toBe(EditorStatus.Created);
    expect(destroy).toHaveBeenCalledTimes(1);
    await destroy.mock.results[0]?.value;
    expect(editor.status).toBe(EditorStatus.Destroyed);
    expect(onReady).toHaveBeenCalledTimes(ready ? 1 : 0);
  } finally {
    view.unmount();
    await Promise.all(destroy.mock.results.map((result) => result.value));
  }
});
