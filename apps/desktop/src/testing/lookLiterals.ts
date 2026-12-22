const COLOUR_PROPERTY = /(?:^|-)color$|^background(?:-color)?$|^(?:fill|stroke)$/;

const RADIUS_PROPERTY = /(?:^|-)radius$/;

const DURATION_PROPERTY = /(?:^|-)(?:duration|delay)$|^(?:transition|animation)$/;

const EASING = /(?:^|[^\w-])ease(?:-in-out|-in|-out)?(?![\w-])|\bcubic-bezier\(/i;

const SHADOW_PROPERTY = /^box-shadow$/;

const FONT_SIZE_PROPERTY = /^font(?:-size)?$/;

const COLOUR_FUNCTION = /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|oklch|oklab|lab|lch|hwb|color-mix|color)\(/i;

const COLOUR_SHORTHAND = /^(?:border(?:-(?:top|right|bottom|left|block|inline)(?:-(?:start|end))?)?|outline|text-shadow|text-decoration|column-rule|background-image)$/;

const NOT_A_COLOUR = new Set(["solid", "dashed", "dotted", "double", "none", "hidden", "inset", "outset", "groove", "ridge", "underline", "overline", "line-through", "wavy", "auto", "to", "top", "right", "bottom", "left", "center", "circle", "ellipse", "at", "inherit", "initial", "unset", "transparent", "currentcolor"]);

const COLOURS_WITHOUT_TOKEN = new Set(["--light", "--lightest"]);

const COLOUR_KEYWORDS_ALLOWED = new Set(["transparent", "inherit", "initial", "unset", "none", "currentcolor"]);

// A time written as digits, or as a template placeholder with a unit (`${ms}ms`, which `inlineStyleCss` writes as `⟨expr⟩ms`), which no scan can read.
const DURATION = /\b\d*\.?\d+m?s\b|⟩m?s\b/;

const FONT_LENGTH = /\b\d*\.?\d+(?:px|em|rem|pt|%)/;

const withoutVars = (value: string): string => value.replace(/var\(--[\w-]+\)/g, " ").trim();

// A CSS-wide keyword hands the property to another rule, so it holds no look of its own.
const HANDED_BACK = new Set(["inherit", "initial", "unset", "revert"]);

const isLiteral = (property: string, value: string): boolean => {
  const rest = withoutVars(value);

  if (HANDED_BACK.has(rest.toLowerCase())) return false;

  if (EASING.test(rest)) return true;

  if (property.startsWith("--")) return !COLOURS_WITHOUT_TOKEN.has(property) && (COLOUR_FUNCTION.test(rest) || DURATION.test(rest));

  if (COLOUR_FUNCTION.test(rest)) return true;

  if (COLOUR_SHORTHAND.test(property)) return rest.split(/[\s,()]+/).some((word) => /^[a-z]+$/i.test(word) && !NOT_A_COLOUR.has(word.toLowerCase()));

  if (COLOUR_PROPERTY.test(property)) return /[a-z]/i.test(rest) && !rest.split(/\s+/).every((word) => COLOUR_KEYWORDS_ALLOWED.has(word.toLowerCase()));

  if (RADIUS_PROPERTY.test(property)) return rest !== "" && rest !== "0";

  if (SHADOW_PROPERTY.test(property)) return rest !== "" && rest !== "none";

  if (DURATION_PROPERTY.test(property)) return DURATION.test(rest) && !/^0m?s$/.test(rest);

  if (FONT_SIZE_PROPERTY.test(property)) return FONT_LENGTH.test(rest) || (property === "font-size" && rest !== "");

  return false;
};

// `[;}]` or the end ends a declaration, so the last one in a rule needs no `;`. A custom property is a definition, so it is flagged only when it holds a colour function, a time or an easing.
const DECLARATION = /(?:^|[\s;{])(-{0,2}[a-z][\w-]*)\s*:\s*([^;{}]+)(?=[;}]|$)/gi;

export function lookLiterals(css: string): string[] {
  const uncommented = css.replace(/\/\*[\s\S]*?\*\//g, "");

  return [...uncommented.matchAll(DECLARATION)].flatMap(([, property = "", value = ""]) =>
    isLiteral(property.toLowerCase(), value.trim().replace(/\s*!important$/i, "")) ? [`${property}: ${value.trim()}`] : [],
  );
}

// A value ends at a comma or newline outside a string, except before a line starting with `?` or `:`, so a ternary or a template literal stays whole.
const INLINE_PAIR = /"?([a-zA-Z][\w-]*)"?\s*:\s*((?:"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|`(?:[^`\\]|\\.)*`|\n\s*(?=[?:])|[^,\n"'`])+)/g;

/** Written as CSS so `lookLiterals` reads inline styles with the same rule. */
export function inlineStyleCss(source: string): string {
  const bodies = [...source.matchAll(/style=\{\{([\s\S]*?)\}\}/g), ...source.matchAll(/:\s*JSX\.CSSProperties\s*=\s*\{([^}]*)\}/g)].map((match) => match[1] ?? "");

  return bodies
    .flatMap((body) => [...body.matchAll(INLINE_PAIR)])
    .map(([, property, value = ""]) => `${property}: ${value.trim().replace(/^(["'`])([\s\S]*)\1$/, "$2").replace(/\$\{[^}]*\}/g, "⟨expr⟩")};`)
    .join("\n");
}
