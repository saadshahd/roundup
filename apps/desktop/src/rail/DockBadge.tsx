import { plainFailure } from "../app/refusalCopy";
import { createEffect, createMemo, mapArray, type Accessor } from "solid-js";
import { attentionHolders } from "./attention";
import type { App } from "../app/seam";
import { appSettings } from "../settings/preferences";
import type { RailState } from "../state/rail";
import { mayRaise, type ProjectAlerts } from "../state/projectAlerts";

export const createDockBadge = (props: {
  app: Pick<App, "setDockBadge">;
  paths: Accessor<readonly string[]>;
  rail: (path: string) => Pick<RailState, "nodes" | "terminals" | "dismissed"> | undefined;
  alerts: (path: string) => ProjectAlerts;
  onFailure: (message: string) => void;
}) => {
  const badged = (path: string) => {
    const rail = props.rail(path);

    if (!rail) return 0;

    const chosen = appSettings().stateAlerts;
    const alerts = props.alerts(path);

    return attentionHolders(rail.nodes, rail.terminals(), rail.dismissed).filter(node => node.alert_level !== "quiet" && node.status && node.status.kind !== "idle" && mayRaise(alerts, node.status.kind) && chosen[node.status.kind].badge).length;
  };

  const counts = mapArray(() => props.paths(), path => createMemo(() => badged(path)));
  const count = createMemo(() => counts().reduce((sum, each) => sum + each(), 0));

  const show = async (shown: number) => {
    try {
      await props.app.setDockBadge(shown);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      props.onFailure(plainFailure(error));
    }
  };

  createEffect(count, shown => {
    void show(shown);
  });
};
