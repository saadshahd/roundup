import { sharedPerProject } from "../state/connectedProject";
import { createTodosState } from "./state";

export const useTodoList = sharedPerProject(connected => createTodosState(connected.app, connected.events, connected.project.path));
