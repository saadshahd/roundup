import { tokenColour } from "../ui/tokenColour";

export type DrawingTheme = "light" | "dark";

export type DrawingColour = { fill: string; ink: string; tone: boolean };

type Rgb = [number, number, number];

export type ColourElement = { id: string; backgroundColor?: string; strokeColor?: string; containerId?: string | null };

const rgbOf = (parts: number[]): Rgb => [parts[0] ?? 0, parts[1] ?? 0, parts[2] ?? 0];

export const drawingTones = ["--pad-blue", "--pad-green", "--pad-amber", "--pad-purple", "--red"];

const NAMED = new Map(Object.entries({
  white: "#ffffff", black: "#000000", red: "#ff0000", green: "#008000", lightgreen: "#90ee90", blue: "#0000ff", lightblue: "#add8e6", yellow: "#ffff00", lightyellow: "#ffffe0", orange: "#ffa500", pink: "#ffc0cb", purple: "#800080", lavender: "#e6e6fa", peachpuff: "#ffdab9", peach: "#ffe5b4", salmon: "#fa8072", gold: "#ffd700", cyan: "#00ffff", teal: "#008080", grey: "#808080", gray: "#808080", lightgrey: "#d3d3d3", lightgray: "#d3d3d3", brown: "#a52a2a", beige: "#f5f5dc", mint: "#98ff98",
}));

const parse = (colour: string): Rgb | null => {
  const text = colour.trim().toLowerCase();
  const hex = /^#([0-9a-f]{3,8})$/.exec(NAMED.get(text) ?? text)?.[1];

  if (hex && [3, 4, 6, 8].includes(hex.length)) {
    const full = hex.length <= 4 ? [...hex].map((digit) => digit + digit).join("") : hex;

    if (full.length === 8 && parseInt(full.slice(6), 16) < 16) return null;

    return rgbOf([0, 2, 4].map((at) => parseInt(full.slice(at, at + 2), 16)));
  }

  const fn = /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:[\s,/]+([\d.]+%?))?\s*\)$/.exec(text);

  if (!fn) return null;

  if (fn[4] !== undefined && parseFloat(fn[4]) / (fn[4].endsWith("%") ? 100 : 1) < 0.06) return null;

  return [Number(fn[1]), Number(fn[2]), Number(fn[3])];
};

const hex = ([r, g, b]: Rgb) => `#${[r, g, b].map((part) => Math.round(Math.min(255, Math.max(0, part))).toString(16).padStart(2, "0")).join("")}`;

const luminance = ([r, g, b]: Rgb) => {
  const lin = (part: number) => (part / 255 <= 0.03928 ? part / 255 / 12.92 : ((part / 255 + 0.055) / 1.055) ** 2.4);

  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
};

export const contrast = (a: Rgb, b: Rgb) => {
  const [high = 0, low = 0] = [luminance(a), luminance(b)].sort((x, y) => y - x);

  return (high + 0.05) / (low + 0.05);
};

const hsl = ([r, g, b]: Rgb) => {
  const [rn, gn, bn] = [r / 255, g / 255, b / 255] as const;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const chroma = max - min;
  const hue = chroma === 0 ? 0 : max === rn ? ((gn - bn) / chroma + 6) % 6 : max === gn ? (bn - rn) / chroma + 2 : (rn - gn) / chroma + 4;

  return { hue: hue * 60, chroma, light: (max + min) / 2 };
};

const hueGap = (a: number, b: number) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));

const token = (name: string): Rgb => parse(tokenColour(name)) ?? [128, 128, 128];

export const inkOn = (fill: Rgb): string => {
  const [text, ground] = [token("--text"), token("--ground")];
  const best = [text, ground].sort((a, b) => contrast(b, fill) - contrast(a, fill))[0] ?? text;

  return hex(contrast(best, fill) >= 4.5 ? best : contrast([0, 0, 0], fill) >= contrast([255, 255, 255], fill) ? [0, 0, 0] : [255, 255, 255]);
};

/** Excalidraw's dark canvas draws through `invert(93%) hue-rotate(180deg)`. */
const FILTER = [
  [-0.574, 1.43, 0.144],
  [0.426, 0.43, 0.144],
  [0.426, 1.43, -0.856],
] as const;

const through = ([r, g, b]: Rgb): Rgb => {
  const flipped = [r, g, b].map((part) => 0.93 * 255 - 0.86 * part);

  return rgbOf(FILTER.map((row) => row.reduce((sum, weight, at) => sum + weight * (flipped[at] ?? 0), 0)));
};

const beforeFilter = (target: Rgb): Rgb => {
  const [[a, b, c], [d, e, f], [g, h, i]] = FILTER;
  const det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);

  const inverse = [
    [(e * i - f * h) / det, (c * h - b * i) / det, (b * f - c * e) / det],
    [(f * g - d * i) / det, (a * i - c * g) / det, (c * d - a * f) / det],
    [(d * h - e * g) / det, (b * g - a * h) / det, (a * e - b * d) / det],
  ];

  const flipped = inverse.map((row) => row.reduce((sum, weight, at) => sum + weight * (target[at] ?? 0), 0));

  return rgbOf(flipped.map((part) => (0.93 * 255 - part) / 0.86));
};

export const canvasColour = (colour: string, theme: DrawingTheme) => {
  const rgb = parse(colour);

  if (!rgb || theme === "light") return colour;
  const grey = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];

  for (let step = 0; step <= 10; step++) {
    const sent = beforeFilter(rgbOf(rgb.map((part) => part + (grey - part) * (step / 10))));

    if (sent.every((part) => part >= -1 && part <= 256) || step === 10) return hex(sent);
  }

  return colour;
};

export const drawnByDarkCanvas = (colour: string) => hex(through(parse(colour) ?? [0, 0, 0]));

export const padDrawingColour = (agentColour: string): DrawingColour | null => {
  const rgb = parse(agentColour);

  if (!rgb) return null;
  const { hue, chroma, light } = hsl(rgb);

  if (chroma < 0.12 || light > 0.95 || light < 0.05) {
    const ground = token("--ground");

    return { fill: hex(ground), ink: inkOn(ground), tone: false };
  }

  const [name = drawingTones[0] ?? ""] = [...drawingTones].sort((a, b) => hueGap(hsl(token(a)).hue, hue) - hueGap(hsl(token(b)).hue, hue));
  const tone = token(name);

  return { fill: hex(tone), ink: inkOn(tone), tone: true };
};

export const padDrawingStroke = (agentColour: string, theme: DrawingTheme): string | null => {
  const mapped = padDrawingColour(agentColour);

  return mapped?.tone ? mapped.fill : null;
};

const split = (list: string) => list.split(/,(?![^(]*\))/);

const PROPERTIES = /^(\s*)(style\s+\S+\s+|classDef\s+\S+\s+)(.+)$/;

export const mapMermaidColours = (text: string, theme: DrawingTheme) =>
  text
    .split("\n")
    .map((row) => {
      const found = PROPERTIES.exec(row.replace(/\r$/, ""));

      if (!found) return row;

      const pairs = split((found[3] ?? "").replace(/;\s*$/, "")).map((pair) => {
        const at = pair.indexOf(":");

        return { key: pair.slice(0, at).trim(), value: pair.slice(at + 1).trim() };
      });

      const fill = pairs.find((pair) => pair.key === "fill");
      const mapped = fill ? padDrawingColour(fill.value) : null;

      const out = pairs.flatMap((pair) => {
        if (pair.key === "color") return mapped ? [] : [`color:${pair.value}`];

        if (pair.key === "fill") return [`fill:${mapped?.fill ?? pair.value}`];

        if (pair.key === "stroke") return [`stroke:${padDrawingStroke(pair.value, theme) ?? pair.value}`];

        return pair.key ? [`${pair.key}:${pair.value}`] : [];
      });

      return `${found[1]}${found[2]}${[...out, ...(mapped ? [`color:${mapped.ink}`] : [])].join(",")}`;
    })
    .join("\n");

type Colours = { backgroundColor?: string; strokeColor?: string };

export type ColourRecord = Map<string, { shown: Colours; written: Colours }>;

export const mapSceneColours = <E extends ColourElement>(elements: E[], theme: DrawingTheme, record: ColourRecord): E[] => {
  const inks = new Map<string, string>();

  const colourOf = (element: E): Colours => {
    const out: Colours = {};
    const fill = element.backgroundColor ? padDrawingColour(element.backgroundColor) : null;
    const stroke = element.strokeColor ? padDrawingStroke(element.strokeColor, theme) : null;

    if (fill) {
      out.backgroundColor = canvasColour(fill.fill, theme);
      inks.set(element.id, theme === "dark" ? inkOn(parse(drawnByDarkCanvas(out.backgroundColor)) ?? [0, 0, 0]) : fill.ink);
    }

    if (stroke) out.strokeColor = canvasColour(stroke, theme);

    return out;
  };

  const shown = elements.map((element) => [element, colourOf(element)] as const);

  return shown.map(([element, colours]) => {
    const ink = element.containerId ? inks.get(element.containerId) : undefined;
    const next = ink ? { ...colours, strokeColor: canvasColour(ink, theme) } : colours;

    if (!next.backgroundColor && !next.strokeColor) return element;

    const written: Colours = {};

    if (element.backgroundColor) written.backgroundColor = element.backgroundColor;

    if (element.strokeColor) written.strokeColor = element.strokeColor;
    record.set(element.id, { shown: next, written });

    return { ...element, ...next };
  });
};

export const unmapColours = <E extends ColourElement>(elements: readonly E[], record: ColourRecord): E[] =>
  elements.map((element) => {
    const own = record.get(element.id);

    if (!own) return element;
    const back = { ...element };

    for (const key of ["backgroundColor", "strokeColor"] as const) {
      if (own.shown[key] !== undefined && element[key] === own.shown[key] && own.written[key] !== undefined) back[key] = own.written[key];
    }

    return back;
  });
