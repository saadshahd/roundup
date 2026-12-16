import { surfaceRank } from "../state/surfaceStack";
import { Show } from "solid-js";
import { lazyOnIdle } from "../app/idleChunks";
import { CHORDS } from "../keys/chords";
import { modalOpen, registerKeys } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import "./styles.css";

const ProjectMap = lazyOnIdle("map.project", () => import("./ProjectMap").then(module => module.ProjectMap));

/** The map's chord and its place in the centre: ⇧⌘G clears the Rail pick and opens it. The map itself loads on idle, outside the entry. */
export const MapView = () => {
  const { rail, daemonExit, showView, hasView } = useConnectedProject();

  registerKeys({ kind: "app" }, [{
    action: CHORDS["map.open"],
    capture: () => ({ available: () => daemonExit() === null && !modalOpen(), invoke: () => { rail.select(null); showView("map", "key"); } }),
  }]);

  return <Show when={hasView("map") && surfaceRank("settings") === 0}><ProjectMap /></Show>;
};
