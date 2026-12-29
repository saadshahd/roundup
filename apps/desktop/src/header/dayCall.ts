import type { ConnectedProject } from "../state/connectedProject";
import { refuseFailedPickUps } from "../rail/dayResult";
import { railCommand } from "../rail/railCommands";
import { copy } from "./copy";

export const dayCall = (open: ConnectedProject | undefined, call: "callItADay" | "pickUp") => {
  if (!open) return;

  const label = copy[call];

  return call === "callItADay"
    ? railCommand(open.rail, { label, terminals: true, call: () => open.app.rpc("agent.callItADay", { scope: "project" }) })
    : railCommand(open.rail, { label, terminals: true, call: async () => { refuseFailedPickUps(await open.app.rpc("agent.pickUp", { id: null, scope: "project", engine: null }), open.rail.nodes); } });
};
