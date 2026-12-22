import { createMemo } from "solid-js";
import type { Actor } from "@contracts/Actor";
import type { ConnectedProject } from "../state/connectedProject";
import { ownersOnRail, sameOwner, type Owner } from "../shelf/scope";
import { copy } from "./copy";
import { createReply } from "../state/read";
import { dirOf } from "../state/panels";

type ExtensionOwner = Owner & { place: "mac" | "ci" };

const RUNS_ON = "runsOn";

export const createExtensionOwners = (connected: Pick<ConnectedProject, "app" | "rail">) => {
  const listed = createReply(() => connected.rail.nodes.filter(node => node.kind === "extension").map(node => node.id).join("\n") || false, async () => {
    const capabilities = await connected.app.rpc("extension.capabilities", null);
    const owning = capabilities.filter(each => each.granted.includes("todos.own"));
    const settings = await Promise.all(owning.map(each => connected.app.rpc("extension.settings", { dir: each.dir })));

    return owning.flatMap((each, at) => {
      const read = settings[at];

      return read?.on ? [{ dir: each.dir, place: read.settings.find(setting => setting.name === RUNS_ON)?.value === "GitHub CI" ? "ci" as const : "mac" as const }] : [];
    });
  });

  return createMemo((): ExtensionOwner[] => (listed.reply() ?? []).flatMap(each => {
    const node = connected.rail.nodes.find(candidate => candidate.kind === "extension" && dirOf(candidate.id) === each.dir);
    const actor: Actor = { kind: "ext", id: `ext:${each.dir}`, parent: null };

    return node ? [{ id: actor.id, name: node.name, actor, place: each.place }] : [];
  }));
};

export const createOwnerShown = (connected: ConnectedProject) => {
  const extensions = createExtensionOwners(connected);

  return (owner: Actor | null) => {
    const extension = extensions().find(each => sameOwner(each.actor, owner));
    const found = extension ?? ownersOnRail(connected).find(each => sameOwner(each.actor, owner));

    return { owner: found?.name ?? copy.unassigned, place: extension?.place };
  };
};
