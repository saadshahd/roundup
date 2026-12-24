import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { createRoot, createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createFakeApp } from "../testing/fakeApp";
import { event, NOW } from "../testing/nodes";
import { connectProject } from "../state/connectedProject";
import { createInbox } from "../inbox/Inbox";
import { ConnectedProjectContext } from "../state/connectedProject";
import { createToastQueue, type Candidate } from "./queue";

afterEach(cleanup);

const candidate = (key: string): Candidate => ({ key, item: key, kind: "needs-you", name: key, line: "asks", selected: false, open: () => null });

describe("n1257a a burst of waiting Toasts places the stack once", () => {
  it("n1257a_coming_back_places_cards_once_for_five_waiting_candidates", () => {
    const [front, setFront] = createSignal(false);
    const queue = createRoot(() => createToastQueue(front, () => {}, Date.now));
    const show = vi.spyOn(queue.toast, "show");

    for (const key of ["a", "b", "c", "d", "e"]) queue.push(candidate(key));

    setFront(true);
    flush();
    fireEvent(window, new Event("focus"));

    const ids = show.mock.calls.map(([card]) => card.id);

    expect(ids).toHaveLength(3);
    expect(new Set(ids).size).toBe(3);
  });
});

const Probe = () => {
  createInbox();

  return <div />;
};

describe("n1257c the Inbox reads the Todo lists once per tick", () => {
  const mount = async () => {
    const app = createFakeApp();
    const reads = { unread: 0, list: 0 };

    app.handlers["todo.unread"] = () => { reads.unread += 1;

 return []; };

    app.handlers["todo.list"] = () => { reads.list += 1;

 return []; };

    const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => NOW);

    render(() => <ConnectedProjectContext value={connected}><Probe /></ConnectedProjectContext>);

    return { app, connected, reads };
  };

  it("n1257c_burst_of_todo_events_refetches_once", async () => {
    const { app, reads } = await mount();

    await vi.waitFor(() => expect(reads.list).toBeGreaterThan(0));

    const before = { ...reads };

    for (let i = 0; i < 5; i += 1) app.emit(event({ name: "todo.deleted", data: { id: i } }));
    await vi.waitFor(() => expect(reads.list).toBe(before.list + 1));

    expect(reads.unread).toBe(before.unread + 1);
  });

  it("n1257c_comment_events_leave_the_todo_list_alone", async () => {
    const { app, reads } = await mount();

    await vi.waitFor(() => expect(reads.list).toBeGreaterThan(0));

    const before = reads.list;

    app.emit(event({ name: "todo.commented", data: { id: 1 } }));
    await vi.waitFor(() => expect(reads.unread).toBeGreaterThan(1));

    expect(reads.list).toBe(before);
  });
});
