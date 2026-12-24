import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import type { MenuItem } from "@contracts/extension_board/MenuItem";
import type { Stage } from "@contracts/extension_board/Stage";
import type { RailNode } from "@contracts/agent/RailNode";

export const JIRA_BOARD_NODE: RailNode = { id: "ext:/jira", name: "jira", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const STAGES: Stage[] = ["todo", "started", "review", "done"];

const menu: MenuItem[] = [{ kind: "action", id: "go", label: "Open in Jira", key: "Enter", action: { name: "go", args: {} } }];

const issue = (index: number, stage: Stage): Element => ({
  kind: "list-row", title: `${stage} issue ${index}: a title long enough to need the full width of its row`, id: `PAY-${index}`,
  slots: [{ text: "5", look: { kind: "pill" } }, { text: "Ada Byron", look: { kind: "person", own: index % 2 === 0 } }, { look: { kind: "stage", stage } }],
  tick: { on: index % 3 === 0, action: { name: "tick", args: { key: `PAY-${index}` } } },
  peek: { id: `PAY-${index}`, facts: [{ label: "Points", value: "5" }] },
  menu,
});

export const jiraBoard = (): CurrentPanel => {
  const issues = STAGES.flatMap((stage, at) => [at * 2 + 1, at * 2 + 2].map(index => ({ key: `issue-${index}`, element: issue(index, stage) })));

  return {
    dir: "/jira", render: "r1",
    panel: { root: "root", elements: {
      root: { kind: "stack", children: ["head", "list", "keys"] },
      head: { kind: "header", mark: "J", title: "Payments", count: issues.length, note: "sprint ends Friday", start: ["view"], end: ["again"] },
      view: { kind: "segments", label: "View", value: "view-list", segments: [{ id: "view-list", label: "List", key: "L", action: { name: "view", args: {} } }, { id: "view-board", label: "Board", key: "B", action: { name: "view", args: {} } }] },
      again: { kind: "button", label: "Refresh", icon: "refresh-cw", key: "R", action: { name: "again", args: {} } },
      list: { kind: "list", label: "Issues", children: issues.map(({ key }) => key) },
      ...Object.fromEntries(issues.map(({ key, element }) => [key, element])),
      keys: { kind: "key-hints", hints: [{ keys: ["B", "L"], label: "board / list" }] },
    } },
  };
};
