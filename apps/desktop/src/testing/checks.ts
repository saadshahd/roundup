// U137: the one module that measures D1 to D14 (docs/design-system.md, "The checks"). `window.__checks()` on the harness page and the u130_ to u137_ tests call it, so a check has one implementation.
// It reads computed style, stylesheet text and the DOM and writes nothing: a hover, press or focus style is read from the stylesheet rules that would apply, never by driving the page into that state.
import { pressCheck, rowCueCheck, rowAlignmentCheck, tabStateCheck } from "./designChecks";
import valueParser from "postcss-value-parser";
import { contrastRgb } from "./contrast";
import { inlineStyleCss, lookLiterals } from "./lookLiterals";

export const CHECK_IDS = ["D1", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "D11", "D12", "D13", "D14", "D16"] as const;

export type CheckId = (typeof CHECK_IDS)[number];

/** One entry of a `checks.json` file, the shape `loop/rules.sh delta` reads (L42). */
export type Check = { status: "pass" | "fail"; value: unknown; selector: string };

export type Checks = Record<CheckId, Check>;

const NOT_MEASURABLE = "not measurable";

const TYPE_STEPS = new Set([11, 12, 13, 14, 15]);

const SPACE_STEPS = new Set([0, 4, 8, 12, 16, 24, 32]);

// docs/motion.md, in seconds. `0` is an instant change.
const MOTION_SECONDS = [0, 0.1, 0.12, 0.15, 0.18, 0.2, 0.25, 0.4];

// U3771's longer completion effects belong only to Todo rows and their progress, never other App motion.
const TODO_MOTION_SECONDS = [...MOTION_SECONDS, 0.42, 0.56, 0.62, 1.1];

const CLICK_TARGET = "button, a[href], input, select, textarea, summary, [role=button], [role=treeitem], [role=tab]";

type Rgba = { r: number; g: number; b: number; a: number };

const parseColour = (value: string): Rgba | null => {
  const hex = /^#([0-9a-f]{6})$/i.exec(value.trim())?.[1];

  if (hex) return { r: parseInt(hex.slice(0, 2), 16), g: parseInt(hex.slice(2, 4), 16), b: parseInt(hex.slice(4, 6), 16), a: 1 };

  const parts = /^rgba?\(([^)]+)\)$/.exec(value.trim())?.[1]?.split(/[\s,/]+/).filter(Boolean).map(Number);

  if (!parts || parts.length < 3 || parts.some(Number.isNaN)) return null;

  return { r: parts[0]!, g: parts[1]!, b: parts[2]!, a: parts[3] ?? 1 };
};

const toHex = ({ r, g, b }: Rgba): string => `#${[r, g, b].map((channel) => Math.round(channel).toString(16).padStart(2, "0")).join("")}`;

const saturation = ({ r, g, b }: Rgba): number => {
  const [max, min] = [Math.max(r, g, b) / 255, Math.min(r, g, b) / 255];
  const lightness = (max + min) / 2;

  return max === min ? 0 : (max - min) / (1 - Math.abs(2 * lightness - 1));
};

const over = (top: Rgba, ground: Rgba): Rgba => ({
  r: top.r * top.a + ground.r * (1 - top.a),
  g: top.g * top.a + ground.g * (1 - top.a),
  b: top.b * top.a + ground.b * (1 - top.a),
  a: 1,
});

const px = (value: string): number | null => (/^-?[\d.]+px$/.test(value.trim()) ? Number.parseFloat(value) : value.trim() === "0" ? 0 : null);

const seconds = (value: string): number[] =>
  value.split(",").map((part) => part.trim()).filter(Boolean).map((part) => (part.endsWith("ms") ? Number.parseFloat(part) / 1000 : Number.parseFloat(part)));

const selectorOf = (el: Element): string => {
  const id = el.getAttribute("data-id");

  return `${el.tagName.toLowerCase()}${el.id ? `#${el.id}` : ""}${el.classList[0] ? `.${el.classList[0]}` : ""}${id ? `[data-id="${id}"]` : ""}`;
};

type Measure = { ok: boolean; value: unknown; selector: string };

type Page = {
  doc: Document;
  view: Window;
  elements: Element[];
  rules: CSSStyleRule[];
  states: Map<":hover" | ":active", CSSStyleRule[]>;
  style: (el: Element) => CSSStyleDeclaration;
  token: (name: string) => string | undefined;
  resolve: (value: string) => string;
};

const rowAndTabCue = (doc: Document, rules: CSSStyleRule[]) => {
  const rows = rowCueCheck(doc, rules);

  return rows.status === "fail" ? rows : tabStateCheck(doc, rules);
};

const styleRulesOf = (doc: Document): CSSStyleRule[] => {
  const walk = (rules: CSSRuleList): CSSStyleRule[] =>
    // SAFETY: a rule with `selectorText` is a CSSStyleRule, and one with `cssRules` is a grouping rule.
    [...rules].flatMap((rule) => ("selectorText" in rule ? [rule as CSSStyleRule] : "cssRules" in rule ? walk((rule as CSSGroupingRule).cssRules) : []));

  return [...doc.styleSheets].flatMap((sheet) => {
    try {
      return walk(sheet.cssRules);
    } catch {
      return [];
    }
  });
};

const rootTokens = (rules: CSSStyleRule[]): Map<string, string> => {
  const tokens = new Map<string, string>();

  for (const rule of rules)
    if (rule.selectorText.trim() === ":root") for (const [, name, value] of rule.cssText.matchAll(/--([\w-]+):\s*([^;}]+)/g)) tokens.set(name!, value!.trim());

  return tokens;
};

const pageOf = (doc: Document): Page => {
  const view = doc.defaultView!;
  // #2020 measured 186 stylesheet traversals per Check call, with D6/D7 taking 1,292 ms under contention.
  const rules = styleRulesOf(doc);
  const tokens = rootTokens(rules);
  const rootStyle = view.getComputedStyle(doc.documentElement);
  const token = (name: string) => rootStyle.getPropertyValue(`--${name}`).trim() || tokens.get(name);
  const resolve = (value: string): string => value.replace(/var\(--([\w-]+)\)/g, (whole, name: string) => token(name) ?? whole);
  // #1679 measured 3,300 style reads for 139 elements; keeping observations within this call avoids repeated declaration cloning.
  const styles = new Map<Element, CSSStyleDeclaration>([[doc.documentElement, rootStyle]]);

  const style = (el: Element) => {
    let computed = styles.get(el);

    if (!computed) {
      computed = view.getComputedStyle(el);
      styles.set(el, computed);
    }

    return computed;
  };

  // An element inside a `display: none` ancestor has no layout, so no check can read it. ui-sdk's live-region announcer is clipped to one pixel, a screen-reader channel with no look to measure.
  const visible = (el: Element): boolean => !el.closest("[hidden], [aria-hidden=true], [data-ui-sdk-announcer]") && style(el).display !== "none" && !(el.parentElement && el.parentElement !== doc.body && !visible(el.parentElement));

  return { doc, view, rules, states: new Map(), elements: [...doc.body.querySelectorAll("*")].filter((el) => !/^(SCRIPT|STYLE)$/.test(el.tagName) && visible(el)), style, token, resolve };
};

const inTerminal = (el: Element) => el.closest(".xterm, [data-terminal]") !== null;

// A rule whose every selector's subject is inside the terminal (xterm's own stylesheet) is exempt, as `inTerminal` exempts its elements.
// Functional pseudo-classes (`:has()`, `:not()`) and anything before a sibling combinator do not place the subject.
const terminalRule = (selectorText: string) => {
  // Quoted strings and attribute selectors (bar `[data-terminal]`) carry no subject, and may hold commas or `.xterm`.
  const plain = selectorText.replace(/"[^"]*"|'[^']*'/g, "").replace(/\[(?!data-terminal\])[^\]]*\]/g, "");
  const parts: string[] = [];
  let depth = 0;
  let start = 0;

  for (let i = 0; i < plain.length; i++) {
    if (plain[i] === "(") depth++;
    else if (plain[i] === ")") depth--;
    else if (plain[i] === "," && depth === 0) {
      parts.push(plain.slice(start, i));
      start = i + 1;
    }
  }

  parts.push(plain.slice(start));

  return parts.every((part) => {
    let bare = part;

    for (let before = ""; before !== bare; ) {
      before = bare;
      bare = bare.replace(/:[\w-]+\([^()]*\)/g, "");
    }

    return /\.xterm|\[data-terminal\]/.test(bare.split(/[+~]/).pop()!);
  });
};

// U7283b: the sheet that owns a rule tells the vendor's from the App's; no value, selector or colour is allow-listed.
const vendorSheets = (doc: Document): Set<CSSStyleSheet | null> =>
  new Set([...doc.querySelectorAll<HTMLStyleElement | HTMLLinkElement>('style[data-vite-dev-id*="@ui-sdk/core/"][data-vite-dev-id$="web.css"], link[href*="@ui-sdk/core/"][href*="web.css"]')].map(el => el.sheet));

const SIDES = { top: ["block-start"], bottom: ["block-end"], left: ["inline-start"], right: ["inline-end"] } as const;

// The properties whose declaration, longhand, logical or shorthand, sets `property`.
const settersOf = (property: string): string[] => {
  // SAFETY: a property named `<kind>-<side>` has a side from SIDES whenever `kind` is margin or padding, the only case that reads it.
  const [kind, side] = property.split("-") as [string, keyof typeof SIDES];

  if (kind !== "margin" && kind !== "padding") return property === "font-size" ? ["font-size", "font"] : [property];

  const axis = side === "top" || side === "bottom" ? "block" : "inline";

  return [property, ...SIDES[side].map(logical => `${kind}-${logical}`), `${kind}-${axis}`, kind];
};

const matches = (el: Element, selector: string): boolean => {
  try {
    return el.matches(selector);
  } catch {
    return false;
  }
};

type Declared = { selector: string; sheet: CSSStyleSheet | null; rule: CSSStyleRule };

// Every style rule of the page, nested ones included, with the selector it has once `&` is the parent's.
const declaredRules = (doc: Document): Declared[] => {
  const walk = (rules: CSSRuleList, parent: string | null): Declared[] =>
    [...rules].flatMap((rule): Declared[] => {
      if ("selectorText" in rule) {
        // SAFETY: a rule with `selectorText` is a CSSStyleRule.
        const own = rule as CSSStyleRule;
        const selector = parent === null ? own.selectorText : own.selectorText.replace(/&/g, `:is(${parent})`);
        // A nested rule that names no `&` still hangs below its parent.
        const joined = parent !== null && !own.selectorText.includes("&") ? `:is(${parent}) ${own.selectorText}` : selector;

        return [{ selector: joined, sheet: own.parentStyleSheet, rule: own }, ...walk(own.cssRules, joined)];
      }

      // SAFETY: a rule with `cssRules` is a grouping rule.
      return "cssRules" in rule ? walk((rule as CSSGroupingRule).cssRules, parent) : [];
    });

  return [...doc.styleSheets].flatMap(sheet => {
    try {
      return walk(sheet.cssRules, null);
    } catch {
      return [];
    }
  });
};

// U7283b: true when the rules matching `el` that declare `property` are all the vendor sheet's, so the App has not set the value D2 judges.
const vendorWins = (page: Page, el: Element, property: string): boolean => {
  const setters = settersOf(property);

  // SAFETY: only an HTML or SVG element carries a `style` attribute, and both have `.style`.
  if (el.getAttribute("style") && setters.some(name => (el as HTMLElement).style.getPropertyValue(name))) return false;

  const vendor = vendorSheets(page.doc);
  const declaring = declaredRules(page.doc).filter(({ rule, selector }) => setters.some(name => rule.style.getPropertyValue(name) !== "") && matches(el, selector));

  return declaring.length > 0 && declaring.every(({ sheet }) => vendor.has(sheet));
};

const colourProperties = ["color", "background-color", "border-top-color", "border-right-color", "border-bottom-color", "border-left-color"] as const;

// D1: nothing but a Token read supplies a colour, font size, radius, shadow or duration.
const d1 = ({ doc, elements, rules }: Page): Measure => {
  const tokenSheets = new Set([...doc.querySelectorAll<HTMLStyleElement>('style[data-vite-dev-id$="/src/tokens.css"]')].map(el => el.sheet));
  const vendor = vendorSheets(doc);

  // CSSOM serializes the permitted unitless zero radius as `0px`; keep nonzero radii in the literal scan.
  const found = rules
    .filter((rule) => !tokenSheets.has(rule.parentStyleSheet) && !vendor.has(rule.parentStyleSheet) && !terminalRule(rule.selectorText))
    .flatMap((rule) => lookLiterals(rule.cssText.slice(rule.cssText.indexOf("{")).replace(/(border(?:-[\w]+)?-radius:\s*)0px\b/g, "$10")).map((literal) => ({ selector: rule.selectorText, literal })));

  const inline = elements.flatMap((el) => lookLiterals(inlineStyleCss(`style={{${(el.getAttribute("style") ?? "").split(";").filter(Boolean).map((pair) => pair.replace(/^\s*([^:]+):\s*(.*)$/, '"$1": "$2"')).join(",")}}}`)).map((literal) => ({ selector: selectorOf(el), literal })));
  const all = [...found, ...inline];

  return { ok: all.length === 0, value: all.map((one) => one.literal), selector: all[0]?.selector ?? "" };
};

const offender = (page: Page, test: (el: Element, style: CSSStyleDeclaration) => object | typeof NOT_MEASURABLE | null): Measure => {
  const hit = page.elements.map((el) => ({ el, found: test(el, page.style(el)) })).find((one) => one.found);

  return { ok: !hit, value: hit ? hit.found : [], selector: hit ? selectorOf(hit.el) : "" };
};

// D2: type and space steps, including U2541’s KeyChip padding and U3708’s Token-derived tree indent.
const d2 = (page: Page): Measure =>
  offender(page, (el, style) => {
    if (inTerminal(el)) return null;

    const size = px(page.resolve(style.fontSize));

    const scale = Number(page.token("interface-scale") ?? 1);
    const inPad = el.closest(".pad-body .reading") !== null;
    // U5574's six steps are one ratio, scoped to Pad document descendants.
    const padBody = (px(page.token("pad-text-base") ?? "") ?? NaN) * scale;
    const padRatio = Number(page.token("pad-type-ratio"));
    const padTypes = inPad ? [-1, 0, 1, 2, 3, 4].map(power => padBody * padRatio ** power) : [];

    if (size !== null && ![20, 24, ...[...TYPE_STEPS].map(step => step * scale), ...padTypes].some(step => Math.abs(size - step) < 0.01) && !vendorWins(page, el, "font-size")) return { fontSize: style.fontSize };

    const level = Number(el.getAttribute("aria-level"));

    const treePadding = el instanceof HTMLElement && el.matches('.todo-list .todo-row[data-todo][role="treeitem"]') &&
      Number.isInteger(level) && level > 0 &&
      (el.style.paddingInlineStart === `calc(var(--space-2) + ${level - 1} * var(--tree-step))` || el.style.getPropertyValue("--todo-depth") === String(level - 1))
      ? (px(page.token("space-2") ?? "") ?? NaN) + (level - 1) * (px(page.token("tree-step") ?? page.token("space-5") ?? "") ?? NaN) : null;

    // U7637a: a Pad in an open fold carries its depth in --todo-depth, as a nested Todo does.
    const padDepth = el instanceof HTMLElement && el.matches(".pad-inset[data-pad]") ? Number(el.style.getPropertyValue("--todo-depth") || 0) : 0;

    const padPadding = padDepth > 0 ? (px(page.token("space-1") ?? "") ?? NaN) + padDepth * (px(page.token("tree-step") ?? page.token("space-5") ?? "") ?? NaN) : null;

    // U8032a: a call row under the open item carries its depth in --flow-depth, one space step in for each level below the item's own step.
    const flowPadding = el instanceof HTMLElement && el.matches('.changes-tree .changes-row[data-row="call"]') ? (px(page.token("space-6") ?? "") ?? NaN) + (px(page.token("space-2") ?? "") ?? NaN) * Number(el.style.getPropertyValue("--flow-depth") || 0) : null;

    const treeSide = style.direction === "rtl" ? "padding-right" : "padding-left";
    const chip = el.matches("kbd.key-chip");
    const chipPadding = px(page.token("key-chip-padding") ?? "");

    const padSpaces = inPad ? [1, 2, 3, 4, 6, 7, 8].map(step => step * (px(page.token("pad-rhythm-base") ?? "") ?? NaN) * scale) : [];

    for (const property of ["margin-top", "margin-right", "margin-bottom", "margin-left", "padding-top", "padding-right", "padding-bottom", "padding-left", "row-gap", "column-gap"]) {
      const value = px(page.resolve(style.getPropertyValue(property)));

      // D1 checks declaration provenance; D2 checks the rendered Token value and
      // the complete chip padding so an on-scale but nonconforming chip also fails.
      const chipSide = chip && (property === "padding-left" || property === "padding-right");
      const chipVertical = chip && (property === "padding-top" || property === "padding-bottom");

      const keyGap = chip && (property === "column-gap" || property === "row-gap") && value === (px(page.token("space-1") ?? "") ?? NaN) / 4;

      // U8012c: the change map's gap is half a space-1 step.
      const mapGap = el.matches(".change-map") && (property === "row-gap" || property === "column-gap") && value === (px(page.token("space-1") ?? "") ?? NaN) / 2;

      // ui-sdk positions a slider thumb with an inline `margin-inline: auto`, which resolves to the free width of its track.
      const thumbMargin = el.matches('[data-slot="slider-thumb"]') && /^margin-(left|right)$/.test(property);

      const conforms = keyGap || mapGap || thumbMargin ? true : chipSide ? chipPadding === 5 && value === chipPadding : chipVertical ? value === 0
        : value === null || SPACE_STEPS.has(value) || padSpaces.some(step => Math.abs(value - step) < 0.01) || (property === treeSide && (treePadding ?? padPadding ?? flowPadding) !== null && value === (treePadding ?? padPadding ?? flowPadding));

      if (!conforms && !(/^(margin|padding)-/.test(property) && vendorWins(page, el, property))) return { [property]: style.getPropertyValue(property) };
    }

    return null;
  });

// jsdom leaves variables unresolved and omits inherited custom properties. Resolve at
// the defining ancestor so a root alias cannot accidentally read a descendant override.
const resolveAt = (page: Page, el: Element, value: string, depth = 0): string => {
  if (depth > 20) throw new Error("cyclic colour Token");

  return value.replace(/var\(--([\w-]+)\)/g, (whole, name: string) => {
    for (let node: Element | null = name.startsWith("root-") ? page.doc.documentElement : el; node; node = node.parentElement) {
      const declared = page.style(node).getPropertyValue(`--${name}`).trim();

      if (declared) return resolveAt(page, node, declared, depth + 1);
    }

    return page.token(name) ? resolveAt(page, page.doc.documentElement, page.token(name)!, depth + 1) : whole;
  });
};

const colourTokens = (page: Page, el: Element): Rgba[] | null => {
  const names = ["red", "amber", "accent", "selected", "selected-hover", "green"];

  if (el.closest(".pad-rich-editor .ProseMirror")) names.push("pad-blue", "pad-amber", "pad-green", "pad-purple", "pad-highlight", "pad-highlight-ink", "blue-12", "green-12", "purple-12", "red-12", "amber-12");

  if (el.closest('[data-button="primary"]')) names.push("button-accent-fill", "button-key-ink");

  const read = names.map((name) => parseColour(resolveAt(page, el, `var(--${name})`)));

  // SAFETY: `every(Boolean)` has just shown no entry is null.
  return read.every(Boolean) ? (read as Rgba[]) : null;
};

const sameColour = (a: Rgba, b: Rgba) => toHex(a) === toHex(b);

// D3: a saturated colour is red, amber, accent or green; with no error or needs-you row on screen, no red or amber, except a machine health dot.
const d3 = (page: Page): Measure => {
  const calm = page.elements.every((el) => !/^(error|needs-you)$/i.test(el.getAttribute("aria-label") ?? "") && !/error|needs-you/.test(el.getAttribute("data-kind") ?? ""));

  return offender(page, (el, style) => {
    const allowed = colourTokens(page, el);

    if (!allowed) return { colour: NOT_MEASURABLE };
    const red = allowed[0]!;
    const amber = allowed[1]!;

    for (const property of colourProperties) {
      const colour = parseColour(resolveAt(page, el, style.getPropertyValue(property)));

      if (!colour || colour.a === 0) continue;

      if (saturation(colour) > 0.15 && !allowed.some((token) => sameColour(token, colour))) return { [property]: style.getPropertyValue(property) };

      if (calm && !el.closest(".pad-rich-editor .ProseMirror, .settings-machine-dot") && (sameColour(red, colour) || sameColour(amber, colour))) return { [property]: style.getPropertyValue(property), calm: true };
    }

    return null;
  });
};

// D4: every Rail, Shelf and Drawer row draws a Glyph, so no Kind is carried by colour alone.
const d4 = ({ doc }: Page): Measure => {
  const rows = [...doc.querySelectorAll("[role=treeitem][data-id], aside li, aside [role=listitem]")].filter((row) => !row.closest(".milkdown-slash-menu") || row.matches("[data-id], [role=listitem], [role=treeitem]"));
  const bare = rows.find((row) => !row.querySelector(".glyph svg, .glyph"));

  return { ok: !bare, value: { rows: rows.length }, selector: bare ? selectorOf(bare) : "" };
};

const uniformLayer = (page: Page, el: Element): Rgba | null => {
  const image = resolveAt(page, el, page.style(el).backgroundImage);
  const wash = /^linear-gradient\((rgba?\([^)]+\)),\s*\1\)$/.exec(image)?.[1];

  return wash ? parseColour(wash) : null;
};

const groundOf = (page: Page, el: Element): Rgba | null => {
  let ground: Rgba = parseColour(page.token("ground") ?? "") ?? { r: 255, g: 255, b: 255, a: 1 };
  const chain: Element[] = [];

  for (let node: Element | null = el; node; node = node.parentElement) chain.unshift(node);

  for (const node of chain) {
    const background = parseColour(resolveAt(page, node, page.style(node).backgroundColor));

    if (background && background.a > 0) ground = over(background, ground);

    // A uniform Token wash paints above the opaque box (U441).
    const image = resolveAt(page, node, page.style(node).backgroundImage);
    const layer = uniformLayer(page, node);

    if (layer) {
      const style = page.style(node);
      const size = resolveAt(page, node, style.backgroundSize);
      const full = !size || size === "auto" || size === "auto auto" || size === "100% 100%";

      if (full) ground = over(layer, ground);
      else return null;
    } else if (image && image !== "none") {
      // U137: only a full wash behind a leading mark has one ground at the text.
      // CSSOM supplies the parsed values; unsupported paint geometry must not pass D5.
      const compound = /^linear-gradient\((rgba?\([^)]+\)),\s*\1\),\s*linear-gradient\((rgba?\([^)]+\)),\s*\2\)$/.exec(image);
      const style = page.style(node);
      const sizes = style.backgroundSize.split(",").map(value => value.trim());
      const positions = style.backgroundPosition.split(",").map(value => value.trim());
      const repeats = style.backgroundRepeat.split(",").map(value => value.trim());
      const origins = style.backgroundOrigin.split(",").map(value => value.trim());
      const clips = style.backgroundClip.split(",").map(value => value.trim());
      const mark = sizes[0]?.match(/^(\d+(?:\.\d+)?)px 100%$/)?.[1];
      const box = node.getBoundingClientRect();
      const range = page.doc.createRange();
      range.selectNodeContents(el);
      const directText = [...el.childNodes].some(node => node.nodeType === 3 && node.textContent?.trim());
      const bounds = el.getBoundingClientRect();
      const content = directText ? range.getBoundingClientRect?.() ?? bounds : bounds;
      const clipX = /^(hidden|clip|auto|scroll)$/.test(page.style(el).overflowX);
      const clipY = /^(hidden|clip|auto|scroll)$/.test(page.style(el).overflowY);

      const text = {
        left: clipX ? Math.max(content.left, bounds.left) : content.left,
        right: clipX ? Math.min(content.right, bounds.right) : content.right,
        top: clipY ? Math.max(content.top, bounds.top) : content.top,
        bottom: clipY ? Math.min(content.bottom, bounds.bottom) : content.bottom,
      };

      const left = box.left + (px(style.borderLeftWidth) ?? 0);
      const wash = compound?.[2] ? parseColour(compound[2]) : null;

      if (!wash || !mark || sizes.length !== 2 || sizes[1] !== "auto" ||
          positions.some(value => value !== "0% 0%") || repeats.some(value => value !== "no-repeat") ||
          origins.some(value => value !== "padding-box") || clips.some(value => value !== "border-box") ||
          style.backgroundBlendMode.split(",").some(value => value.trim() !== "normal") ||
          style.backgroundAttachment.split(",").some(value => value.trim() !== "scroll") ||
          text.left < left + Number(mark) || text.right > box.right || text.top < box.top || text.bottom > box.bottom) return null;

      ground = over(wash, ground);
    }
  }

  return ground;
};

// D5: text 4.5:1 and Glyph tones 3:1 against their own ground; `done` is exempt (U4).
const d5 = (page: Page): Measure => {
  const ratio = (el: Element, property: string) => {
    const colour = parseColour(resolveAt(page, el, page.style(el).getPropertyValue(property)));

    if (!colour) return null;

    const ground = groundOf(page, el);

    return ground ? contrastRgb(over(colour, ground), ground) : NOT_MEASURABLE;
  };

  const ink = (el: Element) => [...el.childNodes].some((node) => node.nodeType === 3 && (node.textContent ?? "").trim() !== "");

  const result = offender(page, (el) => {
    if (el.matches(".glyph") && el.closest('[aria-label="Done"]') === null && !el.querySelector('[aria-label="Done"]')) {
      const found = ratio(el, "color");

      if (found === NOT_MEASURABLE) return NOT_MEASURABLE;

      if (found !== null && found < 3) return { glyph: found };
    } else if (ink(el)) {
      const found = ratio(el, "color");

      if (found === NOT_MEASURABLE) return NOT_MEASURABLE;

      if (found !== null && found < 4.5) return { text: found };
    }

    return null;
  });

  return result;
};

// A rule that applies to `el` once its state pseudo-class is true: the selector without the pseudo-class matches it.
const stateRules = (page: Page, el: Element, pseudo: ":hover" | ":active") => {
  let rules = page.states.get(pseudo);

  if (!rules) {
    rules = page.rules.filter((rule) => rule.selectorText.includes(pseudo));
    page.states.set(pseudo, rules);
  }

  return rules.filter((rule) => {
    const bare = rule.selectorText.split(pseudo).join(":is(*)");

    try {
      return el.matches(bare);
    } catch {
      return false;
    }
  });
};

const declares = (rules: CSSStyleRule[], ...properties: string[]) => rules.some((rule) => properties.some((property) => rule.style.getPropertyValue(property) !== ""));

const clickTargets = (page: Page) => page.elements.filter((el) => el.matches(CLICK_TARGET) && !el.hasAttribute("disabled") && el.getAttribute("aria-disabled") !== "true");

// U353: a text field answers with a caret, so D6's hover and cursor and D7's pressed style do not apply to it.
const pressable = (page: Page) => clickTargets(page).filter((el) => !el.matches('textarea, input:not([type=checkbox], [type=radio], [type=button], [type=submit], [type=range]), select, [contenteditable="true"], [role="treeitem"]:not([tabindex]), [data-dnd-dragging], [data-dnd-dragging] *'));

// D6: each click target has hover, keyboard reachability and a 24 px hit area.
// U4685 region paint follows actual focus; its presence and stable geometry are rendered observations.
const d6 = (page: Page): Measure => {
  const targets = clickTargets(page).filter(el => el.tagName !== "TEXTAREA");
  let measured = 0;

  for (const el of targets) {
    const style = page.style(el);
    // A switch's track is smaller than its hit area: a click anywhere on its label toggles it.
    const hitBox = el.matches("[role=switch]") ? el.closest("label") ?? el : el;
    const height = Math.max(hitBox.getBoundingClientRect().height, px(page.resolve(style.height)) ?? 0, px(page.resolve(style.minHeight)) ?? 0);

    if (height > 0) measured += 1;

    // Every fault of the first failing target is named at once, so one fix answers them all.
    // U353: a text field answers with a caret, so only its hit area is measured.
    const text = el instanceof HTMLInputElement && (el.type === "text" || el.type === "search");

    const missing = text ? [] : (declares(stateRules(page, el, ":hover"), "background", "background-color", "background-image", "color") ? [] : ["hover"]);

    // U7276a: a row's cursor is the arrow at rest and `grabbing` only mid-drag, so a control keeps its pointer.
    const cursorOk = text || style.cursor === "pointer";

    const faults = Object.fromEntries([
      ["height", height > 0 && height < 24 ? height : undefined],
      ["missing", missing.length > 0 ? missing : undefined],
      ["cursor", cursorOk ? undefined : style.cursor],
    ].filter(([, value]) => value !== undefined));

    if (Object.keys(faults).length > 0) return { ok: false, value: faults, selector: selectorOf(el) };
  }

  return targets.length > 0 && measured === 0 ? { ok: false, value: NOT_MEASURABLE, selector: "" } : { ok: true, value: { targets: targets.length }, selector: "" };
};

// D7: a press never adds a background flash (U3528); ink feedback is allowed.
const d7 = (page: Page): Measure => {
  for (const el of pressable(page)) {
    const pressed = stateRules(page, el, ":active");

    if (declares(pressed, "background", "background-image", "background-color", "--button-surface")) {
      return { ok: false, value: { pressedBackground: true }, selector: selectorOf(el) };
    }
  }

  return { ok: true, value: { targets: pressable(page).length }, selector: "" };
};

// D8: floating menus and the Terminal's control overlay use shared elevation; their descendants retain all surface checks.
const d8 = (page: Page): Measure => {
  return offender(page, (el, style) => {
    const hairline = parseColour(resolveAt(page, el, "var(--hairline)"));

    if (!hairline) return { border: NOT_MEASURABLE };

    const formFrame = el.matches('[data-slot="field"] :is([data-slot="input"], [data-slot="textarea"]), .app-dialog-form textarea, .field-frame, .field-inline, .import-prompt, .note-form input, .note-form textarea, .app-select-trigger, .app-combobox-input, .app-checkbox-box, .app-switch-track, .app-radio-mark');
    // VF3: a focused visual block draws its frame in --accent.
    const focusFrame = el.matches(".visual-block:focus-within :is(.visual-drawing-frame, .statechart-chart)");
    const frameColours = formFrame ? ["--form-border", "--accent", "--red", "--disabled"].map(token => parseColour(resolveAt(page, el, `var(${token})`))) : focusFrame ? [parseColour(resolveAt(page, el, "var(--accent)"))] : [];

    for (const side of ["top", "right", "bottom", "left"]) {
      const width = px(style.getPropertyValue(`border-${side}-width`));
      const drawn = style.getPropertyValue(`border-${side}-style`) !== "none" && (width ?? 0) > 0;
      const colour = parseColour(resolveAt(page, el, style.getPropertyValue(`border-${side}-color`)));

      if (drawn && ((width ?? 0) > 1 || !colour || !(sameColour(colour, hairline) && Math.abs(colour.a - hairline.a) <= 0.01) && !frameColours.some(frame => frame && sameColour(colour, frame) && Math.abs(colour.a - frame.a) <= 0.01))) return { [`border-${side}`]: `${style.getPropertyValue(`border-${side}-width`)} ${style.getPropertyValue(`border-${side}-color`)}` };
    }

    const shadow = style.boxShadow;

    // Computed shadows put colour first and expand zero lengths; Tokens put colour last.
    const shadowParts = (value: string) => {
      const nodes = valueParser(resolveAt(page, el, value)).nodes;
      const layers: { colour: Rgba | null; lengths: (number | string)[] }[] = [{ colour: null, lengths: [] }];

      for (const node of nodes) {
        if (node.type === "space" || node.type === "comment") continue;

        if (node.type === "div" && node.value === ",") {
          layers.push({ colour: null, lengths: [] });
          continue;
        }

        const layer = layers.at(-1)!;

        if (node.type === "function") {
          if (layer.colour) return "";
          layer.colour = parseColour(valueParser.stringify(node));

          if (!layer.colour) return "";
        } else if (node.type === "word" && /^-?[\d.]+(?:px)?$/.test(node.value)) {
          layer.lengths.push(Number.parseFloat(node.value));
        } else if (node.type === "word" && node.value === "inset") {
          // Keep the inset marker in one position even if CSSOM moves it.
          layer.lengths.unshift("inset");
        } else return "";
      }

      for (const layer of layers) {
        const inset = layer.lengths[0] === "inset";
        const count = layer.lengths.length - Number(inset);

        if (!layer.colour || count < 2 || count > 4) return "";

        // Omitted blur and spread lengths compute to zero.
        while (layer.lengths.length < 4 + Number(inset)) layer.lengths.push(0);
      }

      return JSON.stringify(layers);
    };

    // U375 requires the Watch overlay to cast the Drawer shadow on its surface.
    const surfaceShadow = el.matches(".shelf[data-open=true], .rail[data-peek] .rail-body, .app-dialog[data-slot=dialog-content][role=dialog], .app-dialog[data-slot=alert-dialog-content][role=alertdialog], .app-menu[data-slot=menu-content][role=menu], .app-popover[data-slot=popover-content], .milkdown-slash-menu, .worktree-panel, .pane .terminal-find, .app-mentions-panel, .owner-picker, .rail-confirm.app-dialog, .todo-delete-confirm.app-dialog, .import-panel, .capture.app-dialog, .new-workstream.app-dialog, .project-settings.app-dialog, .app-select-list[data-slot=select-content][role=listbox]") && shadowParts(shadow) !== "" && shadowParts(shadow) === shadowParts("var(--elevation)");

    if (shadow && shadow !== "none" && !surfaceShadow && !el.matches("aside, aside *, .bubble") && el.tagName !== "ASIDE") return { boxShadow: shadow };

    const backdrop = (node: Element) => (page.style(node).getPropertyValue("backdrop-filter") || "none") !== "none";

    if (backdrop(el) && [...el.querySelectorAll("*")].some(backdrop)) return { backdropFilter: "nested" };

    return null;
  });
};

// D9: accepted timings; reduced motion permits only a 150 ms opacity fade.
const d9 = (page: Page): Measure => {
  const reduced = page.view.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;

  return offender(page, (el, style) => {
    const steps = el.closest(".todo-row, .todo-progress") ? TODO_MOTION_SECONDS : MOTION_SECONDS;

    const permitted = (duration: number, fade: boolean) => duration === 0 || (reduced
      ? fade && Math.abs(duration - 0.15) <= 0.15 * 0.25
      : steps.some(step => Math.abs(duration - step) <= step * 0.25));

    const animations = el.getAnimations?.() ?? [];

    const opacityOnly = (animation: Animation) => animation.effect instanceof KeyframeEffect
      && animation.effect.getKeyframes().every(frame => Object.keys(frame).every(key => ["opacity", "offset", "computedOffset", "easing", "composite"].includes(key)));

    for (const animation of animations) {
      const duration = Number(animation.effect?.getTiming().duration);

      if (!Number.isNaN(duration) && !permitted(duration / 1000, opacityOnly(animation))) return { duration: duration / 1000, reduced };
    }

    const transitionFade = style.transitionProperty.split(",").every(property => property.trim() === "opacity");
    const animationFade = animations.length > 0 && animations.every(opacityOnly);

    const declared = [
      ...seconds(style.transitionDuration).map(duration => ({ duration, fade: transitionFade })),
      ...seconds(style.animationDuration).map(duration => ({ duration, fade: animationFade })),
    ];

    const bad = declared.find(({ duration, fade }) => !Number.isNaN(duration) && !permitted(duration, fade));

    return bad === undefined ? null : { duration: bad.duration, reduced };
  });
};

// D11: the Thread's column is at most `--measure` wide, no line holds more than 120 characters, and every row's text starts at one x within 1 px. A screen with no Thread has nothing to measure and passes.

const THREAD_ROWS = ".thread-header .thread-goal, .thread-row, .thread-sender, .thread-body, .thread-card-body, .thread-card-answer, .thread-card-meta, .thread-composer textarea, .thread-answering";

const MAX_LINE = 120;

const d11 = (page: Page): Measure => {
  const columns = [...page.doc.querySelectorAll<HTMLElement>(".thread-column")].filter((el) => page.elements.includes(el));

  if (columns.length === 0) return { ok: true, value: "no Thread", selector: "" };

  const token = (page.token("measure") ?? "").trim();
  const rem = Number.parseFloat(page.style(page.doc.documentElement).fontSize) || 16;
  const limit = Number.parseFloat(token) * (token.endsWith("rem") ? rem : 1);

  if (Number.isNaN(limit)) return { ok: false, value: NOT_MEASURABLE, selector: "" };

  const wide = columns.find((el) => el.getBoundingClientRect().width > limit + 1);

  if (wide) return { ok: false, value: { column: wide.getBoundingClientRect().width, limit }, selector: selectorOf(wide) };

  const starts = [...page.doc.querySelectorAll<HTMLElement>(THREAD_ROWS)].flatMap((el) =>
    page.elements.includes(el) && el.getBoundingClientRect().width > 0 ? [{ el, x: el.getBoundingClientRect().left + (Number.parseFloat(page.style(el).paddingLeft) || 0) }] : [],
  );

  // A Thread whose rows have no layout (jsdom) cannot be measured: D11 fails, never passes by default.
  if (starts.length === 0) return { ok: false, value: NOT_MEASURABLE, selector: "" };

  const base = starts[0];
  const off = base && starts.find((row) => Math.abs(row.x - base.x) > 1);

  if (off) return { ok: false, value: { x: off.x, expected: base.x }, selector: selectorOf(off.el) };

  let measured = 0;

  for (const el of page.doc.querySelectorAll<HTMLElement>(".thread-goal, .thread-body, .thread-card-body")) {
    const height = el.getBoundingClientRect().height;

    if (height === 0) continue;

    measured += 1;

    const style = page.style(el);

    // U422: a line cut at its box with an ellipsis shows only what the column holds, and the column is already at most `--measure` wide.
    if (style.whiteSpace === "nowrap" && style.overflow === "hidden") continue;

    const lineHeight = Number.parseFloat(style.lineHeight) || Number.parseFloat(style.fontSize) * 1.2;
    const lines = lineHeight > 0 ? Math.max(1, Math.round(height / lineHeight)) : 1;
    const longest = Math.max(...(el.textContent ?? "").split("\n").map((line) => Math.ceil(line.length / lines)));

    if (longest > MAX_LINE) return { ok: false, value: { characters: longest }, selector: selectorOf(el) };
  }

  const texts = page.doc.querySelectorAll(".thread-goal, .thread-body, .thread-card-body").length;

  return texts > 0 && measured === 0 ? { ok: false, value: NOT_MEASURABLE, selector: "" } : { ok: true, value: { columns: columns.length, limit }, selector: "" };
};

// D12 to D14 (U360): the Shelf's rows. A screen with no Shelf row passes; a row with no layout fails with "not measurable".

const SHELF_LISTS = ["todos", "pads"] as const;

type ShelfRowBox = { row: Element; list: (typeof SHELF_LISTS)[number]; box: DOMRect };

const shelfRows = (page: Page): ShelfRowBox[] =>
  SHELF_LISTS.flatMap((list) =>
    [...page.doc.querySelectorAll(`.shelf section[aria-label="${list}" i] .shelf-row`)].flatMap((row) => (page.elements.includes(row) ? [{ row, list, box: row.getBoundingClientRect() }] : [])),
  );

const measurable = (rows: ShelfRowBox[]) => rows.some(({ box }) => box.width > 0 && box.height > 0);

const widest = (found: { diff: number; row: Element }[]): Measure => {
  const worst = found.reduce<{ diff: number; row: Element } | null>((top, one) => (top === null || one.diff > top.diff ? one : top), null);

  return { ok: !worst || worst.diff <= 1, value: worst?.diff ?? 0, selector: worst ? selectorOf(worst.row) : "" };
};

// D12: glyphs and names share a Token indent step at each tree depth.
// U3727 includes the entry field’s text edge.
const d12 = (page: Page): Measure => {
  const rows = shelfRows(page);

  if (rows.length === 0) return { ok: true, value: "no Shelf row", selector: "" };

  if (!measurable(rows)) return { ok: false, value: NOT_MEASURABLE, selector: "" };

  const left = (el: Element | null) => el?.getBoundingClientRect().left ?? 0;
  const found: { diff: number; row: Element }[] = [];

  for (const list of SHELF_LISTS) {
    const own = rows.filter((one) => one.list === list);

    const indent = (row: Element) => {
      const level = list === "pads" ? row.closest("[data-shelf-group]")?.getAttribute("aria-level") : row.getAttribute("aria-level");
      const nested = list === "pads" && row instanceof HTMLElement ? Number(row.style.getPropertyValue("--todo-depth") || 0) : 0;

      return (Number(level ?? 1) - 1 + nested) * parseFloat(page.token("tree-step") ?? page.token("space-5") ?? "0");
    };

    const glyphs = own.flatMap(({ row }) => {
      const glyph = row.querySelector(".shelf-glyph")?.firstElementChild;

      return glyph ? [left(glyph) - indent(row)] : [];
    });

    const tickOnly = (row: Element) => list === "todos" && row.querySelector(".shelf-glyph .todo-tick") !== null
      && row.querySelector(".shelf-glyph > [data-state]") === null;

    const textLeft = (row: Element) => {
      const field = row.querySelector(".entry-field");

      return (field ? left(field) + (px(page.style(field).paddingLeft) ?? 0) + (px(page.style(field).borderLeftWidth) ?? 0)
        : left(row.querySelector(".shelf-title"))) - indent(row);
    };

    for (const tick of [false, true]) {
      const titles = own.filter((one) => tickOnly(one.row) === tick).map(({ row }) => ({ left: textLeft(row), row }));

      if (titles.length < 2) continue;

      const min = titles.reduce((a, b) => a.left < b.left ? a : b);
      const max = titles.reduce((a, b) => a.left > b.left ? a : b);

      const row = max === titles[0] ? min.row : max.row;

      found.push({ diff: max.left - min.left, row: row.querySelector(".entry-field") ?? row });
    }

    own.forEach(({ row }) => {
      found.push({ diff: glyphs.length ? Math.max(...glyphs) - Math.min(...glyphs) : 0, row });

      for (const line of [...(row.querySelector(".shelf-text")?.children ?? [])].filter(line => line.textContent?.trim() && !line.matches(".todo-group-status"))) found.push({ diff: Math.abs(left(line) - left(row.querySelector(".shelf-title"))), row });
    });
  }

  return widest(found);
};

// D13 and D16: in the Shelf and in the Thread a mono word is an id, a path or code; every other text node is `--font-ui`.
const monoOffenders = (page: Page, regions: Element[]): Element[] => {
  const mono = page.resolve("var(--font-mono)");
  const offenders: Element[] = [];

  for (const region of regions) {
    const walker = page.doc.createTreeWalker(region, 4);

    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const el = node.parentElement;

      if (!el || (node.textContent ?? "").trim() === "" || !page.elements.includes(el) || el.closest('[data-mono], code, kbd, samp')) continue;

      if (el.closest('[data-button]') && !el.closest('.tab-name, .shelf-group-name, .overview-name')) continue;

      if (page.resolve(page.style(el).fontFamily) === mono) offenders.push(el);
    }
  }

  return offenders;
};

const d13 = (page: Page): Measure => {
  const shelves = [...page.doc.querySelectorAll(".shelf")];

  if (!shelves.some((shelf) => shelf.querySelector(".shelf-row"))) return { ok: true, value: 0, selector: "" };

  const offenders = monoOffenders(page, shelves);

  return { ok: offenders.length === 0, value: offenders.length, selector: offenders[0] ? selectorOf(offenders[0]) : "" };
};

// D16 (U425): as D13 for the Thread, and no Agent name wraps: a name is one line, cut with an ellipsis.
const d16 = (page: Page): Measure => {
  const threads = [...page.doc.querySelectorAll(".thread")].filter((el) => page.elements.includes(el));

  if (threads.length === 0) return { ok: true, value: "no Thread", selector: "" };

  const offenders = monoOffenders(page, threads);
  const wrapping = threads.flatMap((thread) => [...thread.querySelectorAll(".thread-row-name, .thread-done-name")]).filter((el) => page.style(el).whiteSpace !== "nowrap");
  const bad = [...offenders, ...wrapping];

  return { ok: bad.length === 0, value: { mono: offenders.length, wrapping: wrapping.length }, selector: bad[0] ? selectorOf(bad[0]) : "" };
};

// D14: no row is a card, gaps within each list are equal space steps, and no title shows more than two lines or overflows its row.
const d14 = (page: Page): Measure => {
  // A pointer drag moves rows by `translate` only, so a row's box less its translate is its place in the list's layout, its place at lift.
  const placed = (row: Element, box: DOMRect) => {
    const shift = px(page.style(row).translate.split(" ")[1] ?? "") ?? 0;

    return { top: box.top - shift, bottom: box.bottom - shift };
  };

  // A lifted row floats over its neighbours (M6); its in-flow placeholder holds its place in the list.
  const rows = shelfRows(page).filter(({ row }) => !row.matches("[data-dnd-dragging]"));

  if (rows.length === 0) return { ok: true, value: "no Shelf row", selector: "" };

  if (!measurable(rows)) return { ok: false, value: NOT_MEASURABLE, selector: "" };

  for (const { row } of rows) {
    const style = page.style(row);
    const ground = parseColour(page.resolve(style.backgroundColor));
    const drawn = ["top", "right", "bottom", "left"].some((side) => style.getPropertyValue(`border-${side}-style`) !== "none" && style.getPropertyValue(`border-${side}-style`) !== "" && (px(style.getPropertyValue(`border-${side}-width`)) ?? 0) > 0);

    if (ground && ground.a > 0) return { ok: false, value: { backgroundColor: style.backgroundColor }, selector: selectorOf(row) };

    if (drawn) return { ok: false, value: { border: style.borderTopWidth }, selector: selectorOf(row) };

    if (style.boxShadow && style.boxShadow !== "none") return { ok: false, value: { boxShadow: style.boxShadow }, selector: selectorOf(row) };
  }

  const between: number[] = [];
  const heads: number[] = [];
  const listOf = (row: Element) => row.closest(".shelf-list") ?? row.closest("section");

  for (const list of SHELF_LISTS) {
    const own = rows.filter((one) => one.list === list);
    const head = own[0]?.row.closest("section")?.querySelector(".group-head");

    own.slice(1).forEach((one, index) => {
      const previous = own[index]!;

      // The done fold begins another list; its separation is not a gap between neighbours.
      if (listOf(one.row) === listOf(previous.row)) {
        // U3800a: the room a drag opens for the dragged row is a row-sized gap, not empty spacing between rows; a gap that holds the dragged row's height holds its room.
        const room = listOf(one.row)?.querySelector("[data-dnd-dragging]")?.getBoundingClientRect().height ?? 0;
        const gap = placed(one.row, one.box).top - placed(previous.row, previous.box).bottom;
        const occupied = room > 0 && gap >= room ? room : 0;

        between.push(gap - occupied);
      }
    });

    if (head && own[0]) heads.push(placed(own[0].row, own[0].box).top - head.getBoundingClientRect().bottom);
  }

  const sections = SHELF_LISTS.flatMap((list) => page.doc.querySelector(`.shelf section[aria-label="${list}" i]`) ?? []);
  const lists = sections.length === 2 ? [sections[1]!.getBoundingClientRect().top - sections[0]!.getBoundingClientRect().bottom] : [];

  for (const gap of [...between, ...heads, ...lists]) if (!SPACE_STEPS.has(Math.round(gap))) return { ok: false, value: { gap }, selector: "" };

  const equal = (gaps: number[]) => gaps.every((gap) => Math.abs(gap - gaps[0]!) <= 1);

  if (!equal(between) || !equal(heads)) return { ok: false, value: { between, heads }, selector: "" };

  for (const { row, box } of rows) {
    const title = row.querySelector(".shelf-title");

    if (!title) continue;

    const style = page.style(title);
    const lineHeight = Number.parseFloat(style.lineHeight) || Number.parseFloat(style.fontSize) * 1.2;
    const lines = lineHeight > 0 ? Math.round(title.getBoundingClientRect().height / lineHeight) : 1;

    if (lines > 2) return { ok: false, value: { lines }, selector: selectorOf(row) };

    if (title.getBoundingClientRect().right > box.right + 1) return { ok: false, value: { overflow: title.getBoundingClientRect().right - box.right }, selector: selectorOf(row) };
  }

  return { ok: true, value: { rows: rows.length }, selector: "" };
};

const MEASURES: Record<Exclude<CheckId, "D10" | "D11" | "D12" | "D13" | "D14" | "D16">, (page: Page) => Measure> = { D1: d1, D2: d2, D3: d3, D4: d4, D5: d5, D6: d6, D7: d7, D8: d8, D9: d9 };

const BY_ID: Record<Exclude<CheckId, "D10">, (page: Page) => Measure> = { ...MEASURES, D11: d11, D12: d12, D13: d13, D14: d14, D16: d16 };

/** D1 to D14 and D16 for what is on screen now, in the colour scheme and media the page is in. A check that cannot measure fails with `"not measurable"`. */
export function runChecks(doc: Document = document): Checks {
  const page = pageOf(doc);

  const measure = (id: Exclude<CheckId, "D10">): Check => {
    if (page.elements.length === 0) return { status: "fail", value: NOT_MEASURABLE, selector: "" };

    try {
      const { ok, value, selector } = BY_ID[id](page);

      if (!ok) return { status: "fail", value, selector };
      const extension = id === "D4" ? pressCheck(doc, page.rules) : id === "D7" ? rowAndTabCue(doc, page.rules) : id === "D8" ? rowAlignmentCheck(doc) : null;

      return extension?.status === "fail" ? extension : { status: "pass", value: extension ? { original: value, extension: extension.value } : value, selector };
    } catch {
      return { status: "fail", value: NOT_MEASURABLE, selector: "" };
    }
  };

  // SAFETY: `MEASURES` has one entry for every id but D10, and `measure` returns a Check for each.
  const nine = Object.fromEntries((Object.keys(MEASURES) as Exclude<CheckId, "D10" | "D11" | "D12" | "D13" | "D14" | "D16">[]).map((id) => [id, measure(id)])) as Record<Exclude<CheckId, "D10" | "D11" | "D12" | "D13" | "D14" | "D16">, Check>;
  const failing = Object.entries(nine).filter(([, check]) => check.status === "fail").map(([id]) => id);
  const view = page.view;

  return {
    ...nine,
    D10: {
      status: failing.length === 0 ? "pass" : "fail",
      value: { failing, scheme: view.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light", contrast: view.matchMedia?.("(prefers-contrast: more)").matches ? "more" : "no-preference", viewport: `${view.innerWidth}x${view.innerHeight}` },
      selector: "",
    },
    D11: measure("D11"),
    D12: measure("D12"),
    D13: measure("D13"),
    D14: measure("D14"),
    D16: measure("D16"),
  };
}
