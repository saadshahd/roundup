export type Heard = "asked" | "received" | "parsed" | "drawn" | "presented";

export type SwitchPart = "selected" | "committed" | "laid_out" | "counted" | Heard;

export type SwitchLine = {
  parts: Partial<Record<SwitchPart, number>>;
  painter: "reused" | "made" | null;
  context: "kept" | "new" | null;
};

type Open = {
  at: number;
  own: SwitchLine["parts"];
  heard: Map<string, Partial<Record<Heard, number>>>;
  shown: () => HTMLElement | null;
  painter: { id: string; element: HTMLElement } | null;
  used: Pick<SwitchLine, "painter" | "context"> | null;
};

export const nextLayout = (run: () => void): void => {
  const observer = new ResizeObserver(() => {
    observer.disconnect();
    run();
  });

  observer.observe(document.body);
};

export const paintOver = (run: () => void): void => {
  const channel = new MessageChannel();

  channel.port1.onmessage = () => {
    channel.port1.close();
    run();
  };

  channel.port2.postMessage(null);
};

export const createSwitchLines = (now: () => number, root: Document, layout: (run: () => void) => void, painted: (run: () => void) => void) => {
  const seen = new WeakSet<Element>();
  let open: Open | null = null;

  const partsOf = ({ own, heard, painter }: Open): SwitchLine["parts"] => {
    const { drawn, presented, ...before } = (painter && heard.get(painter.id)) ?? {};
    const blank = drawn === undefined || before.parsed === undefined || drawn < before.parsed;

    return { ...own, ...before, ...!blank && { drawn }, ...!blank && presented !== undefined && { presented } };
  };

  const usedBy = ({ painter }: Open): Pick<SwitchLine, "painter" | "context"> => {
    const canvas = painter?.element.querySelector("canvas:not([class])");

    return {
      painter: painter && (seen.has(painter.element) ? "reused" : "made"),
      context: canvas ? (seen.has(canvas) ? "kept" : "new") : null,
    };
  };

  const settle = (): void => {
    if (open) open.used = usedBy(open);

    open = null;

    for (const element of root.querySelectorAll("[data-terminal], [data-terminal] canvas:not([class])")) seen.add(element);
  };

  const begin = (at: number, shown: Open["shown"]) => {
    const line: Open = { at, own: {}, heard: new Map(), shown, painter: null, used: null };

    open = line;

    return {
      counted: (ms: number) => { line.own.counted = ms; },
      read: (): SwitchLine => ({ parts: partsOf(line), ...line.used ?? usedBy(line) }),
    };
  };

  const selected = (): void => {
    if (open) open.own.selected = now() - open.at;
  };

  const look = (): void => {
    const line = open;

    if (!line || line.painter) return;

    const element = line.shown();

    if (!element) return;

    line.painter = { id: element.dataset.terminal ?? "", element };
    line.own.committed = now() - line.at;
    layout(() => { line.own.laid_out = now() - line.at; });
  };

  const mark = (part: "asked" | "received" | "parsed" | "drawn", id: string): void => {
    const line = open;

    if (!line) return;

    const heard = line.heard.get(id) ?? {};

    line.heard.set(id, heard);

    const { drawn, parsed } = heard;
    const wasBlank = part === "drawn" && drawn !== undefined && parsed !== undefined && drawn < parsed;

    if (heard[part] !== undefined && !wasBlank) return;

    const ms = now() - line.at;

    heard[part] = ms;

    if (part !== "drawn") return;

    delete heard.presented;
    layout(() => painted(() => { if (heard.drawn === ms) heard.presented = now() - line.at; }));
  };

  return { settle, begin, selected, look, mark };
};
