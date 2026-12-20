import { render } from "@solidjs/web";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { workstream } from "../testing/nodes";
import { withScopeRow } from "../testing/showEverything";
import { BoardCentre } from "./BoardCentre";
import { SB19_BOX } from "./sb19Box";
import "../tokens.css";
import "../styles.css";

const HOME = "home";

export const sb19Fixture = async (root: HTMLElement) => {
  const app = createFakeApp();
  const items = [{ id: SB19_BOX.id, owner: { kind: "user" as const, id: "you", parent: null }, element: SB19_BOX }];

  Object.assign(app.handlers, {
    "rail.tree": () => withScopeRow([workstream(HOME, { name: "sketch" })]),
    "board.read": () => ({ items: structuredClone(items), revision: 1 }),
    "board.edit": () => ({ revision: 2 }),
    "board.presence": () => null,
    "board.readPresence": () => ({ actors: [] }),
    "board.readLibrary": () => ({ libraryItems: [] }),
    "board.saveLibrary": () => null,
  });

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  await connected.rail.settled();
  connected.rail.select(HOME);
  root.style.cssText = "position: fixed; inset: 40px 0 0 0; width: auto; height: auto;";
  render(() => (
    <div class="window" style={{ position: "absolute", inset: "0" }}>
      <ConnectedProjectContext value={connected}>
        <BoardCentre />
      </ConnectedProjectContext>
    </div>
  ), root);
  root.dataset.ready = "true";
};
