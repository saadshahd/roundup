import { plainFailure } from "../app/refusalCopy";
import { createEffect, createMemo, type Accessor } from "solid-js";
import type { Holder as RailNode } from "./attention";
import type { App } from "../app/seam";
import { appSettings } from "../settings/preferences";
import { mayRaise, type ProjectAlerts } from "../state/projectAlerts";

export const createDockBadge = (props: { app: Pick<App, "setDockBadge">; rails: Accessor<readonly { alerts: ProjectAlerts; nodes: readonly Partial<Pick<RailNode, "status" | "alert_level">>[] }[]>; onFailure: (message: string) => void }) => {
  const count = createMemo(() => {
    const chosen = appSettings().stateAlerts;

    return props.rails().reduce((sum, { alerts, nodes }) => sum + nodes.filter(node => node.alert_level !== "quiet" && node.status && node.status.kind !== "idle" && mayRaise(alerts, node.status.kind) && chosen[node.status.kind].badge).length, 0);
  });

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
