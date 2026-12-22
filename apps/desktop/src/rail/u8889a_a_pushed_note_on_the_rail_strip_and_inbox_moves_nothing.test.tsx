import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { ConnectedProjectContext } from "../state/connectedProject";
import { agent, event } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { mountTodos, todo } from "../todos/testHarness";
import { Inbox } from "../inbox/Inbox";
import { copy as inboxCopy } from "../inbox/copy";
import { StateMark } from "../ink/StateMark";
import { copy } from "./copy";
import { mountRail, rowOf, settled } from "./railFixture";
import { removeByKey } from "./menu/u5991Harness";
import { createSignal, flush } from "solid-js";

afterEach(cleanup);

const ownElements = (scope: ParentNode) => [...scope.querySelectorAll("*")].filter(element => !element.closest(".app-toasts"));

const noStatusLine = () => expect(document.querySelectorAll(".mounted-line")).toHaveLength(0);

it("u8889a_a_pushed_note_on_the_rail_strip_and_inbox_moves_nothing: state mark", () => {
  const [text, setText] = createSignal<string | null>(null);
  const view = render(() => <div><StateMark text={text()} /><p>next</p></div>);
  const before = ownElements(view.container);
  const region = screen.getByRole("status");

  setText("Loading resources…");
  flush();
  expect(region.textContent).toBe(region.getAttribute("aria-label"));
  expect(region.textContent).not.toBe("");
  expect(ownElements(view.container)).toEqual(before);

  setText(null);
  flush();
  expect(view.container.querySelector(".state-mark")?.getAttribute("aria-label")).toBeNull();
  expect(ownElements(view.container)).toEqual(before);
});

it("u8889a_a_pushed_note_on_the_rail_strip_and_inbox_moves_nothing: removal failure", async () => {
  const mounted = await mountRail([agent("first", "done", "finished", { terminal_id: null, order: 0 })]);
  const tree = mounted.app.handlers["rail.tree"] ?? (() => []);
  const removed = new Set<string>();
  const sent: string[] = [];

  mounted.app.handlers["rail.tree"] = async params => (await tree(params)).filter(node => !removed.has(node.id));
  mounted.app.handlers["rail.remove"] = ({ id, operation }) => {
    removed.add(id);
    sent.push(operation ?? "");

    return { removed: [], kept: [], deletion: { project: "p", id, operation: operation ?? "", restored: false } };
  };

  mounted.app.handlers["rail.deletion"] = () => null;
  await settled();

  removeByKey("first");
  await waitFor(() => expect(sent).toHaveLength(1));
  removed.delete("first");
  mounted.app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });
  await settled();
  const before = ownElements(rowOf("first"));
  mounted.app.emit(event({ name: "rail.removalFailed", data: { operation: sent[0] ?? "", ids: ["first"], text: "disk full", causes: [] } }));

  const toasts = await screen.findByRole("region", { name: "Updates" });
  await waitFor(() => expect(within(toasts).getByRole("button", { name: copy.retry })).toBeTruthy());
  expect(ownElements(rowOf("first"))).toEqual(before);
  noStatusLine();

  fireEvent.click(within(toasts).getByRole("button", { name: copy.dismissFailure }));
  await waitFor(() => expect(within(toasts).queryByRole("button", { name: copy.retry })).toBeNull());
});

it("u8889a_a_pushed_note_on_the_rail_strip_and_inbox_moves_nothing: inbox count", async () => {
  const mounted = await mountTodos([todo(1)]);
  const view = render(() => <ConnectedProjectContext value={mounted.connected}><ToastHost><Inbox /></ToastHost></ConnectedProjectContext>);

  await within(view.container).findByText(inboxCopy.inboxEmpty);
  const count = view.container.querySelector(".inbox-count");
  const before = ownElements(view.container).filter(element => !element.matches(".overview-quiet"));

  expect(count).not.toBeNull();
  expect(count?.textContent).toBe("");
  expect(before).toContain(count);
});
