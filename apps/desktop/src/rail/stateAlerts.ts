import type { AlertLevel } from "@contracts/agent/AlertLevel";
import type { Kind } from "@contracts/Kind";
import type { StateAlert } from "../app/seam";
import { appSettings } from "../settings/preferences";
import { mayRaise, type ProjectAlerts } from "../state/projectAlerts";
import { stateLabel } from "./copy";

const WINDOW_MS = 5000;

export type StateAlerts = {
  changed(agent: { key: string; id: string; name: string; kind: Kind; after?: Kind | undefined; selected: boolean; level?: AlertLevel; project?: ProjectAlerts }): { chime: boolean };
};

const choiceOf = (level: AlertLevel, kind: Kind): { alert: boolean; sound: boolean } =>
  level === "all" || kind === "idle" ? { alert: true, sound: true } : appSettings().stateAlerts[kind];

const raises = (level: AlertLevel, project: ProjectAlerts, kind: Kind, ended: boolean): boolean =>
  level !== "quiet" && mayRaise(project, kind) && (kind !== "idle" || level === "all" || ended);

const reach = (level: AlertLevel, kind: Kind, front: boolean, selected: boolean) => {
  const choice = choiceOf(level, kind);
  const alert = choice.alert && !front;
  const sound = choice.sound;

  return (!alert && !sound) || (front && selected) ? null : { alert, sound };
};

const onceWithin = (window: number, now: () => number) => {
  const last = new Map<string, number>();

  return (key: string): boolean => {
    const at = now();
    const before = last.get(key);

    if (before !== undefined && at - before < window) return false;
    last.set(key, at);

    return true;
  };
};

export const createStateAlerts = (
  send: (alert: StateAlert) => Promise<void>,
  inFront: () => boolean,
  onFailure: (message: string | null) => void,
  now: () => number = Date.now,
): StateAlerts => {
  const admits = onceWithin(WINDOW_MS, now);

  return {
    changed: ({ key, id, name, kind, after, selected, level = "default", project = "all" }) => {
      const none = { chime: false };
      const ended = kind === "idle" && after === "working";
      const shown = ended ? "done" : kind;

      if (!raises(level, project, kind, ended)) return none;

      const reached = reach(level, shown, inFront(), selected);

      if (!reached || !admits(key)) return none;

      const { alert, sound } = reached;
      const toast = kind === "needs-you" || kind === "error";

      if (alert || (sound && !toast)) {
        send({ agent: id, title: name, body: stateLabel(shown), alert, sound: sound && !toast }).then(
          () => onFailure(null),
          (failure: Error) => onFailure(failure.message),
        );
      }

      return { chime: sound && toast };
    },
  };
};
