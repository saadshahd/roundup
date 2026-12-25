import { Show } from "solid-js";
import type { PrNeed } from "@contracts/agent/PrNeed";
import type { RailNode } from "@contracts/agent/RailNode";
import type { WorktreeCiState } from "@contracts/agent/WorktreeCiState";
import { logFailureAs } from "../app/log";
import { Icon } from "../ink/Icon";
import { railAge } from "../shelf/Age";
import { useDisplayNow } from "../state/clock";
import { useConnectedProject } from "../state/connectedProject";
import { IconButton } from "../ui/IconButton";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";
import { ownKeys } from "./rows";

type Connected = ReturnType<typeof useConnectedProject>;

type RowPr = { number: number; draft: boolean; url?: string | undefined; need: PrNeed | null; ci: WorktreeCiState | null; readAt: number | null; refusing: boolean };

const needOf = (ci: WorktreeCiState | undefined): PrNeed | null => ci === "failed" ? "check-failed" : ci === "conflicts" ? "conflicts" : null;

const prOf = (connected: Connected, node: RailNode): RowPr | null => {
  if (node.kind !== "agent") return null;

  const read = connected.worktrees.read(node.id);
  const { pr, ci, github_refusing } = read?.failure === null ? read.state : {};
  const number = pr?.number ?? node.pr_number;
  const old = [pr, ci].flatMap(fact => fact?.stale && fact.read_at !== undefined ? [fact.read_at * 1000] : []);

  return number === undefined ? null : {
    number,
    draft: pr?.draft === true,
    url: pr?.url,
    need: node.pr_need ?? needOf(ci?.state),
    ci: ci?.state ?? null,
    readAt: old.length ? Math.min(...old) : null,
    refusing: github_refusing === true && old.length > 0,
  };
};

export const PrMark = (props: { node: RailNode }) => {
  const connected = useConnectedProject();
  const pr = () => prOf(connected, props.node);
  const now = useDisplayNow(() => (pr()?.readAt ?? null) !== null);

  return <Show when={pr()}>{shown => {
    const state = () => {
      const { need, ci } = shown();

      return need ? copy.prNeed[need] : ci ? copy.prChecks[ci] : "";
    };

    const read = () => {
      const at = shown().readAt;

      return at === null ? "" : copy.prReadAgo(railAge(at, now()));
    };

    const said = () => [copy.prNamed(shown().number, shown().draft), state(), read(), shown().refusing ? copy.prRefusing : ""].filter(Boolean).join(copy.comma);

    const icon = () => <Icon name={shown().draft ? "pr-draft" : "pr"} />;

    return <Show when={shown().url} fallback={<Tip kind="changing" text={said()}>{trigger => <span {...trigger()} class="pr-mark" data-need={shown().need ?? undefined} role="img" aria-label={said()}>{icon()}</span>}</Tip>}>{url =>
      <Tip kind="changing" text={said()}>{trigger => <IconButton bare {...trigger()} {...ownKeys} class="pr-mark" data-need={shown().need ?? undefined} aria-label={`${said()}${copy.comma}${copy.worktreePrOpens}`}
        onClick={click => { click.stopPropagation(); connected.app.openTarget({ kind: "url", url: url() }).catch(logFailureAs(copy.openPrLog, undefined)); }}>{icon()}</IconButton>}</Tip>}</Show>;
  }}</Show>;
};
