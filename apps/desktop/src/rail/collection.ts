import type { TreeItemData } from "@ui-sdk/solid/tree";
import { copy } from "./copy";
import { isWorkstream } from "../state/railTopology";
import type { RailRow } from "./layout";

export const railItems = (rows: readonly RailRow[]): TreeItemData[] => {
  const root: TreeItemData = { value: "", label: "", children: [] };
  const path: TreeItemData[] = [root];

  for (const row of rows) {
    const item: TreeItemData =
      row.kind === "fold"
        ? {
            value: row.key,
            label: copy.foldLabel(row),
            children: [],
          }
        : isWorkstream(row.node) || row.node.kind === "group"
          ? { value: row.node.id, label: row.node.name, children: [] }
          : { value: row.node.id, label: row.node.name };

    const parent = path[row.depth];

    if (!parent)
      throw new Error(`no item parent at depth ${row.depth} for ${item.value}`);

    (parent.children ??= []).push(item);
    path.length = row.depth + 1;
    path.push(item);
  }

  return root.children ?? [];
};

export const branchesOf = (items: readonly TreeItemData[]): string[] =>
  items.flatMap((item) =>
    item.children ? [item.value, ...branchesOf(item.children)] : [],
  );
