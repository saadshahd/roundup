import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { createSignal, flush, onSettled, untrack } from "solid-js";
import type { ComponentProps } from "@solidjs/web";
import type { Pad } from "@contracts/pad/Pad";
import type PadRichEditor from "./PadRichEditor";
import { PadDrawer } from "./PadDrawer";
import { ConnectedProjectContext } from "../state/connectedProject";
import { usePadList } from "./padList";
import { copy } from "./copy";
import { USER } from "./owner";
import { deferred, openShelf, padOf, RpcError, waitForReload, writeAdopted } from "./padsFixture";

// eslint-disable-next-line anti-slop/no-module-mocking
vi.mock("./PadRichEditor", () => ({ default: (props: ComponentProps<typeof PadRichEditor>) => {
  let text = untrack(() => props.text);
  const [shown, setShown] = createSignal(text);
  let baseline = text;
  onSettled(() => {
    props.onReady({
      getText: () => text === "unmappable" ? null : text,
      setText: value => { baseline = value; text = value; setShown(value); },
      unchanged: () => text === baseline,
      focus: () => {},
      snapshot: () => ({ source: baseline, text, document: "{}", trailingCaret: false }),
      restoreDocument: () => true,
      selection: () => ({ start: 1, end: 1, direction: "none" }),
      selectedText: () => "", restoreSelection: () => {},
      scrollToHeading: () => {},
      caretHeading: () => null,
    });
  });

  return <textarea aria-label="Pad body" value={shown()} onInput={event => { text = event.currentTarget.value; setShown(text); props.onChange(); props.onText(text); }} onFocusOut={event => props.onBlur(event.relatedTarget)} />;
} }));

afterEach(() => { cleanup(); vi.useRealTimers(); });

const open = async (recovery = false) => {
  const original = padOf("notes", USER, "old");
  const other = padOf("other", USER, "unrelated");
  const setup = await openShelf([original, other]);
  const acknowledged = vi.fn();
  const lateFailure = vi.fn();

  const retained = recovery ? setup.connected.drafts.edit({ surface: "pads", object: original.incarnation, recipient: null }, { originalName: "notes", source: "retained", base: "old", baseRevision: 1 }, null, "ordinary", null).draft : null;
  flush();

  const Body = () => {
    const list = usePadList();

    return <PadDrawer name="notes" pads={list.pads} {...(retained ? { recovery: { project: "/p", revision: retained.revision, list } } : {})} onLateFailure={lateFailure} onAcknowledged={acknowledged} />;
  };

  setup.connected.drawer.open(() => <ConnectedProjectContext value={setup.connected}><Body /></ConnectedProjectContext>, "key");

  if (!retained) fireEvent.click(await screen.findByRole("button", { name: "Edit" }));

  const field = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Pad body" });

  return { ...setup, original, other, acknowledged, lateFailure, field };
};

it.each(["open", "closed", "other", "recreated"])("p3557c_failure_lifetime_acknowledges_original_%s", async mode => {
  const { app, state, connected, original, other, field, acknowledged } = await open();
  const reply = deferred<Pad>();
  app.handlers["pad.write"] = ({ text }) => {
    if (text !== "submitted") throw new RpcError(-32000, "Newer save refused");

    return reply.promise;
  };

  fireEvent.input(field, { target: { value: "submitted" } });
  flush();
  fireEvent.focusOut(field);
  await waitFor(() => { if (app.calls.filter(call => /pad.write/.test(call.method)).length !== 1) throw new Error("Pad request has not arrived"); });
  fireEvent.input(field, { target: { value: "newer\n  exact ☕  " } });
  flush();

  const newer = connected.drafts.list().at(-1)!;
  state.pads = [{ ...original, text: "submitted", revision: 2 }, other];
  const before = app.calls.filter(call => call.method === "pad.list").length;
  app.emit({ actor: USER, name: "pad.changed", data: { name: "notes" } });
  await waitForReload(app, before);
  expect(acknowledged).not.toHaveBeenCalled();

  if (mode !== "open") { connected.drawer.close("key"); flush(); }

  if (mode === "other" || mode === "recreated") {
    const current = mode === "other" ? other : { ...original, incarnation: "replacement-notes" };
    state.pads = [current, ...(mode === "other" ? [original] : [other])];
    connected.drawer.open(() => <ConnectedProjectContext value={connected}><PadDrawer name={current.name} pads={() => state.pads} onLateFailure={() => {}} onAcknowledged={acknowledged} /></ConnectedProjectContext>, "key");
    fireEvent.click(await screen.findByRole("button", { name: "Edit" }));
    await screen.findByRole("textbox", { name: "Pad body" });
  }

  reply.resolve({ ...original, text: "submitted", revision: 2 });
  await waitFor(() => expect(acknowledged.mock.calls.map(([incarnation]) => incarnation)).toEqual(["fixture-notes"]));
  expect(connected.drafts.list()).toContainEqual(expect.objectContaining({ revision: newer.revision, destination: newer.destination, value: newer.value, selection: newer.selection }));

  if (mode === "open") expect(field.value).toBe("newer\n  exact ☕  ");
});

it.each(["failed", "closed-failed", "unknown", "mapping", "discard"])("p3557c_failure_lifetime_does_not_acknowledge_%s", async mode => {
  const { app, connected, original, field, acknowledged, lateFailure } = await open();
  const reply = deferred<Pad>();
  app.handlers["pad.write"] = () => reply.promise;
  fireEvent.input(field, { target: { value: mode === "mapping" ? "unmappable" : "submitted" } });
  flush();
  fireEvent.focusOut(field);

  if (mode === "mapping") {
    flush();
    expect(app.calls.filter(call => /pad.write/.test(call.method))).toEqual([]);
  } else {
    await waitFor(() => { if (app.calls.filter(call => /pad.write/.test(call.method)).length !== 1) throw new Error("Pad request has not arrived"); });

    if (mode === "closed-failed") { connected.drawer.close("key"); flush(); }

    reply.reject(mode !== "unknown" ? new RpcError(mode === "discard" ? -32003 : -32000, "Write refused") : new Error("Reply lost"));

    if (mode === "closed-failed") await waitFor(() => expect(lateFailure).toHaveBeenCalledWith("Write refused"));
    else await screen.findByText(mode === "unknown" ? "Reply lost" : mode === "discard" ? "Pad changed" : "Write refused");

    if (mode === "unknown") {
      app.handlers["pad.read"] = () => ({ ...original, text: "submitted" });
      const reads = app.calls.filter(call => /pad.read/.test(call.method)).length;
      fireEvent.click(screen.getByText("Resume"));
      await waitFor(() => { if (app.calls.filter(call => /pad.read/.test(call.method)).length !== reads + 1) throw new Error("Pad request has not arrived"); });
      await writeAdopted();
    }

    if (mode === "discard") {
      fireEvent.click(screen.getByText("Use theirs"));
      flush();
      expect(connected.drafts.list()).toEqual([]);
    }
  }

  expect(acknowledged).not.toHaveBeenCalled();
});

it.each([false, true])("p3557c_failure_lifetime_recovery_acknowledges_only_resumed_write_%s", async close => {
  const { app, connected, original, acknowledged } = await open(true);
  const reply = deferred<Pad>();
  app.handlers["pad.write"] = () => reply.promise;
  expect(acknowledged).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Resume"));
  await waitFor(() => { if (app.calls.filter(call => /pad.write/.test(call.method)).length !== 1) throw new Error("Pad request has not arrived"); });

  if (close) { connected.drawer.close("key"); flush(); }

  reply.resolve({ ...original, text: "retained", revision: 2 });
  await waitFor(() => expect(acknowledged.mock.calls.map(([incarnation]) => incarnation)).toEqual(["fixture-notes"]));
  expect(connected.drafts.list()).toEqual([]);
});

it("u6249d_an_unmappable_edit_offers_copy_my_text", async () => {
  const { app, field } = await open();
  const clipboard = vi.fn(async () => {});
  vi.spyOn(app, "clipboardWrite").mockImplementation(clipboard);
  fireEvent.input(field, { target: { value: "unmappable" } });
  flush();
  fireEvent.focusOut(field);

  fireEvent.click(await screen.findByRole("button", { name: "Copy my text" }));
  expect(clipboard).toHaveBeenCalledWith("unmappable");
});

it("u6249d_copy_my_text_follows_the_source_mapping_kind_not_the_message", async () => {
  const { app, field } = await open();
  app.handlers["pad.write"] = () => { throw new RpcError(-32000, copy.padSourceMappingFailed); };

  fireEvent.input(field, { target: { value: "refused" } });
  flush();
  fireEvent.focusOut(field);
  await screen.findByText(copy.padSourceMappingFailed);
  expect(screen.queryByRole("button", { name: copy.copyMyText })).toBeNull();

  fireEvent.input(field, { target: { value: "unmappable" } });
  flush();
  fireEvent.focusOut(field);
  expect(await screen.findByRole("button", { name: copy.copyMyText })).toBeTruthy();
});
