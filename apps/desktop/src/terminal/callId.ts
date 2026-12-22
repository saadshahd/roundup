import { logBug } from "../app/log";

export const refusedForNoId = (method: string, id: string | null | undefined): boolean => {
  if (id) return false;

  logBug(`${method}: missing terminal id`);

  return true;
};
