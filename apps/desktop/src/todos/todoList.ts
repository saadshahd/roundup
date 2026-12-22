import { sharedPerProject } from "../state/connectedProject";
import { createTodosState } from "./state";

/** One shared `todo.list` with its bounded `todo.listHanded` facts, refetched as U15 says, serves the Shelf, the Drawer and every Rail row (U60); it logs no Touch. The fetch and the subscription end with the last reader. */
export const useTodoList = sharedPerProject(connected => createTodosState(connected.app, connected.events, connected.project.path));
