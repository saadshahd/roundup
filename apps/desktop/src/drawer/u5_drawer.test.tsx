import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it } from "vitest";
import type { Actor } from "@contracts/Actor";
import type { Todo } from "@contracts/todo/Todo";
import { RpcError } from "../app/seam";
import { createFakeApp } from "../testing/fakeApp";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createDrawer } from "./drawer";
import { DrawerHost } from "./DrawerHost";
import { OpenItem } from "./OpenItem";
import { ToastHost } from "../testing/toastHost";

const USER: Actor = { kind: "user", id: "you", parent: null };

const TODO: Todo = { id: 3, title: "refresh tokens", body: "", done: false, revision: 1, blockers: [], blocked: false, created_at: 0, updated_at: 0, creator: USER, home: null, owner: null, refs: [], priority: null, pr: null };

const drawerSetup = (reduced = false) => {
  const drawer = createDrawer();
  const [reducedMotion, setReducedMotion] = createSignal(reduced);
  render(() => <DrawerHost drawer={drawer} reducedMotion={reducedMotion} />);

  return { drawer, setReducedMotion, panel: screen.getByLabelText("Drawer") };
};

afterEach(cleanup);

describe("u5 Drawer and last touch", () => {

  it("u5_the_drawer_shows_a_light_close_word_that_closes_it", () => {
    const { drawer } = drawerSetup();
    drawer.open(() => <p>detail</p>);
    flush();

    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    flush();

    expect(drawer.content()).toBeNull();
  });

  it("u5_opening_another_drawer_replaces_the_open_one", () => {
    const { drawer } = drawerSetup();
    drawer.open(() => <p>first</p>);
    flush();

    drawer.open(() => <p>second</p>);
    flush();

    expect([screen.queryByText("first"), screen.queryByText("second")].map(Boolean)).toEqual([false, true]);
  });

  it("u5_a_closed_drawer_unmounts_its_content_at_once_under_reduced_motion", () => {
    const { drawer } = drawerSetup(true);
    drawer.open(() => <p>detail</p>);
    flush();

    drawer.close();
    flush();

    expect(screen.queryByText("detail")).toBeNull();
  });


  it("u5_a_failed_read_shows_its_message_in_the_drawer_and_keeps_the_window", async () => {
    const app = createFakeApp();
    app.handlers["todo.get"] = () => Promise.reject(new RpcError(-32001, "no todo 3"));
    const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
    await connected.rail.settled();

    render(() => (
      <ToastHost><ConnectedProjectContext value={connected}>
        <p>window</p>
        <OpenItem item="todo:3" read={() => connected.app.rpc("todo.get", { id: 3 })}>
          {(todo) => <p>{todo.title}</p>}
        </OpenItem>
      </ConnectedProjectContext></ToastHost>
    ));

    expect([(await screen.findByText("no todo 3")).className, screen.getByText("window").textContent]).toEqual([
      "ink",
      "window",
    ]);
  });
});
