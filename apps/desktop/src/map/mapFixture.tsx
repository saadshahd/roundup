import type { ProjectMap as Read } from "@contracts/project/ProjectMap";
import { render, screen, waitFor } from "@solidjs/testing-library";
import { expect } from "vitest";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { NOW } from "../testing/nodes";
import { ProjectMap } from "./ProjectMap";

export const stage = (width: number, height: number) => {
  const own = (name: "clientWidth" | "clientHeight", value: number) => Object.defineProperty(HTMLElement.prototype, name, { configurable: true, get() { return this instanceof HTMLElement && this.classList.contains("map-stage") ? value : 0; } });

  own("clientWidth", width);
  own("clientHeight", height);
};

export const mountMap = async (answer: () => Read) => {
  const app = createFakeApp();
  app.handlers["project.map"] = answer;
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => true, () => NOW, () => null);

  render(() => <ConnectedProjectContext value={connected}><ProjectMap /></ConnectedProjectContext>);
  await screen.findByRole("region", { name: "Map" });
  await waitFor(() => expect(document.querySelectorAll(".map-level:not([inert]) .map-tile").length).toBeGreaterThan(0));

  return { app, connected };
};
