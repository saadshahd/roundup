import { globSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { Plugin as PostcssPlugin } from "postcss";
import type { ConfigEnv, Plugin, UserConfig } from "vite";

let production = false;

const root = resolve(import.meta.dirname, "../..");

let sources: string | undefined;

// Libraries emit classes the sources never spell (milkdown, ProseMirror, xterm, OverlayScrollbars), so only the App's own prefixes can be judged dead.
const owned = /^(?:rail|shelf|todo|row|folded|storage|note|triage|pad|ink|app|bubble|drawer)-/;

const live = (name: string) => {
  if (!owned.test(name)) return true;

  sources ??= globSync("src/**/*.{ts,tsx}", { cwd: root, exclude: file => /\.test\.tsx?$/.test(file) || file.startsWith("src/testing/") }).concat("index.html").map(file => readFileSync(`${root}/${file}`, "utf8")).join("\n");

  if (sources.includes(name)) return true;

  for (let dash = name.indexOf("-"); dash >= 0; dash = name.indexOf("-", dash + 1)) {
    if (sources.includes(`${name.slice(0, dash + 1)}\${`) || (dash > 0 && sources.includes(`}${name.slice(dash)}`))) return true;
  }

  return false;
};

const group = /:(is|where|not|has)\(/g;

const closing = (text: string, open: number) => {
  let depth = 1;

  for (let at = open; at < text.length; at++) {
    if (text[at] === "(") depth++;
    else if (text[at] === ")" && --depth === 0) return at;
  }

  return text.length;
};

const split = (text: string) => {
  const parts: string[] = [];
  let depth = 0;
  let from = 0;

  for (let at = 0; at < text.length; at++) {
    if (text[at] === "(" || text[at] === "[") depth++;
    else if (text[at] === ")" || text[at] === "]") depth--;
    else if (text[at] === "," && depth === 0) { parts.push(text.slice(from, at)); from = at + 1; }
  }

  return [...parts, text.slice(from)];
};

const classes = (text: string) => [...text.matchAll(/(?<![\w-])\.(-?[a-zA-Z_][\w-]*)/g)].map(found => found[1] ?? "");

/** :not() and :has() stay whole: a dead class there is still a valid selector. */
const prune = (selector: string): string | null => {
  let out = "";
  let from = 0;

  group.lastIndex = 0;

  for (let found = group.exec(selector); found; found = group.exec(selector)) {
    const open = found.index + found[0].length;
    const close = closing(selector, open);
    const inner = selector.slice(open, close);

    out += selector.slice(from, found.index);
    from = Math.min(close + 1, selector.length);

    if (found[1] === "not" || found[1] === "has") out += selector.slice(found.index, from);
    else {
      const arguments_ = split(inner).map(prune).filter((argument): argument is string => argument !== null);

      if (arguments_.length === 0) return null;

      out += `:${found[1]}(${arguments_.join(",")})`;
    }

    group.lastIndex = from;
  }

  const rest = out + selector.slice(from);
  const outside = rest.replace(/:(?:not|has)\((?:[^()]|\([^()]*\))*\)/g, "").replace(/:(?:is|where)\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)/g, "");

  return classes(outside).every(live) ? rest : null;
};

/** A rule needing a class no source file names never matches, yet every style recalculation tests it. Only the production build drops them, since dev HMR adds classes after the sheet loads. */
export const setCommand = (command: string) => { production = command === "build"; };

export const deadClassRules = () => ({
  vite: { name: "roundup-dead-class-rules", config: (_config: UserConfig, env: ConfigEnv) => { setCommand(env.command); } } satisfies Plugin,
  postcss: {
    postcssPlugin: "roundup-dead-class-rules",
    Once(root) {
      const file = root.source?.input.file ?? "";

      if (!production || file.includes("/node_modules/") || !file.includes("/src/")) return;

      root.walkRules(rule => {
        if (rule.parent?.type === "atrule" && rule.parent.name.endsWith("keyframes")) return;

        const pruned = rule.selectors.map(prune);
        const kept = pruned.filter((selector): selector is string => selector !== null);

        if (kept.length === 0) rule.remove();
        else if (kept.join("\n") !== rule.selectors.join("\n")) rule.selectors = kept;
      });
      root.walkAtRules(at => { if (at.nodes?.length === 0) at.remove(); });
    },
  } satisfies PostcssPlugin,
});
