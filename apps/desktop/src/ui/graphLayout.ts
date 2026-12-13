import type ELKClass from "elkjs/lib/elk.bundled.js";

export type Point = { x: number; y: number };

export type Size = { width: number; height: number };

export type Layout = {
  width: number;
  height: number;
  boxes: Record<string, Point>;
  routes: Record<string, Point[]>;
  labels: Record<string, Point>;
};

export type LayoutOptions = { elk?: Record<string, string> };

export type LayoutGraph = (
  boxes: [string, Size][],
  moves: [string, string, string, Size?][],
  direction?: "DOWN" | "RIGHT",
  options?: LayoutOptions,
) => Promise<Layout>;

export const loadLayout = async (load: () => Promise<{ default: typeof ELKClass }> = () => import("elkjs/lib/elk.bundled.js")): Promise<LayoutGraph> => {
  const { default: ELK } = await load();
  const elk = new ELK();

  return async (boxes, moves, direction = "DOWN", options = {}) => {
    const graph = await elk.layout({
      id: "root",
      layoutOptions: {
        "elk.algorithm": "layered",
        "elk.direction": direction,
        "elk.edgeRouting": "SPLINES",
        "elk.edgeLabels.inline": "true",
        ...options.elk,
      },
      children: boxes.map(([id, size]) => ({ id, ...size })),
      edges: moves.map(([id, from, to, label]) => ({
        id,
        sources: [from],
        targets: [to],
        labels: label ? [{ text: id, ...label }] : [],
      })),
    });

    const point = (at: { x: number; y: number }) => ({ x: at.x, y: at.y });

    const labelAt = (edge: {
      labels?: { x?: number; y?: number; width?: number; height?: number }[];
    }) => {
      const label = edge.labels?.[0];

      return {
        x: (label?.x ?? 0) + (label?.width ?? 0) / 2,
        y: (label?.y ?? 0) + (label?.height ?? 0) / 2,
      };
    };

    return {
      width: (graph.width ?? 0) + 1,
      height: (graph.height ?? 0) + 1,
      boxes: Object.fromEntries(
        (graph.children ?? []).map((child) => [
          child.id,
          { x: child.x ?? 0, y: child.y ?? 0 },
        ]),
      ),
      labels: Object.fromEntries(
        (graph.edges ?? []).map((edge) => [edge.id, labelAt(edge)]),
      ),
      routes: Object.fromEntries(
        (graph.edges ?? []).map((edge) => {
          const section = edge.sections?.[0];

          return [
            edge.id,
            section
              ? [
                  point(section.startPoint),
                  ...(section.bendPoints ?? []).map(point),
                  point(section.endPoint),
                ]
              : [],
          ];
        }),
      ),
    };
  };
};
