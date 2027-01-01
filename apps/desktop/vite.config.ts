import { globSync, readFileSync } from "node:fs";
import postcss from "postcss";
import valueParser from "postcss-value-parser";
import { fileURLToPath } from "node:url";
import solid from "vite-plugin-solid";
import { visualizer } from "rollup-plugin-visualizer";
import { compression } from "vite-plugin-compression2";
import { configDefaults, defineConfig } from "vitest/config";
import { realDaemon, realDaemonFromEnv } from "./src/testing/realDaemonPlugin.ts";
import { captureTests } from "./src/testing/captures.ts";
import { cheapVendorHas } from "./src/testing/vendorHas.ts";
import { deadClassRules } from "./src/testing/deadClasses.ts";
import { browserTests } from "./src/testing/browserTests.ts";
import TimedSequencer from "./src/testing/shardSequencer.ts";

import { buildModules } from "./scripts/budgets/build.ts";

const deadClasses = deadClassRules();

const queryTokens = new Map<string, string>();

postcss.parse(readFileSync(new URL("./src/tokens.css", import.meta.url), "utf8")).walkDecls(declaration => {
  if (declaration.prop.startsWith("--query-")) queryTokens.set(declaration.prop, declaration.value);
});

const selectedCaptures = captureTests(process.env.ROUNDUP_CAPTURES);

const captures = selectedCaptures?.files;


const captureIds = selectedCaptures?.ids;

const startupOnly = captureIds?.includes("U4590") && !captureIds.some(id => ["U463", "U2773g", "U2875d", "U3037d"].includes(id));

if (captureIds) process.env.ROUNDUP_CAPTURES = captureIds.join(",");

type CaptureSelection = { fileParallelism?: boolean; testNamePattern?: RegExp };

const captureSelection: CaptureSelection = {};

if (captures) {
  captureSelection.fileParallelism = false;

  if (captureIds?.every(id => id === "U4590")) captureSelection.testNamePattern = /^(u4590_|u3517[a-d]_|u3529|u4592_|s3806c_)/i;
  else if (startupOnly) captureSelection.testNamePattern = /^(?!u463_|u2773[ag]_|u2875d_real_import_)/i;
}

const captureExcludes = captures ? globSync("src/**/*.test.{ts,tsx}").filter(file => !captures.includes(file)) : [];

const served = realDaemonFromEnv(process.env);

const webkitGuards = [
  "src/ui/s3806a_interruption.test.tsx",
  "src/ui/s3806b_app_agent_actions.test.tsx",
  "src/ui/s3806b_app_todo_workstream_actions.test.tsx",
  "src/ui/s3806b_bubble_actions.test.tsx",
  "src/ui/s3806b_rail_actions.test.tsx",
  "src/ui/s3806b_review_actions.test.tsx",
  "src/terminal/s3806c_scale.test.ts",
];

const heavy = ["src/**/*_browser.test.{ts,tsx}", "src/**/*_rendered.test.{ts,tsx}", "src/**/*real*.test.{ts,tsx}", "src/todos/u3718_owner_drag.test.ts",
  "src/changes/u7610b_responsive_webkit.test.ts",
  "src/phone/ph_iphone_webkit.test.ts",
  "src/terminal/s14_styles_before_code_webkit.test.ts",
  "src/testing/u144_harness_route.test.tsx"];

const browser = browserTests(fileURLToPath(new URL(".", import.meta.url)));

const browserSetup = ["src/testing/warmChrome.ts", "src/testing/globalAppServer.ts"];

export default defineConfig({
  optimizeDeps: { exclude: ["@ui-sdk/core"] },
  build: { manifest: true, rolldownOptions: { output: { codeSplitting: { groups: [{ name: "solid", test: /\/node_modules\/(?:solid-js|@solidjs\/web)\// }] } } } },
  plugins: [deadClasses.vite, solid({ performanceTracks: process.env["VITEST"] === undefined }), buildModules(),
    compression({ include: /\.wasm$/, algorithms: ["gzip"], deleteOriginalAssets: true }), visualizer({ filename: "../../target/release-modules.json", template: "raw-data" }), ...(served ? [realDaemon(served)] : []), {
    name: "roundup-dev-ready",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use("/__roundup_ready", async (_request, response) => {
        try {
          const client = server.environments.client;

          if (!client) throw new Error("Vite has no client environment");
          const urls = new Set(["/src/main.tsx"]);

          for (const url of urls) {
            if (response.destroyed) return;

            const transformed = await client.transformRequest(url);
            const module = await client.moduleGraph.getModuleByUrl(url);

            if (!transformed || !module) throw new Error(`Vite could not transform ${url}`);

            for (const imported of module.importedModules) urls.add(imported.url);
          }

          response.writeHead(204).end();
        } catch (error) {
          response.writeHead(500, { "Content-Type": "text/plain" });
          response.end(String(error));
        }
      });
    },
  }],
  css: {
    postcss: {
      plugins: [
        cheapVendorHas(),
        deadClasses.postcss,
        {
          postcssPlugin: "roundup-query-tokens",
          Once(root) {
            const reduced = postcss.atRule({ name: "media", params: "(prefers-reduced-motion: reduce)" });
            const rule = postcss.rule({ selector: ":root" });

            const motionTokens = new Set<string>();

            root.walkDecls(/^--(?:duration|delay)-/, declaration => { motionTokens.add(declaration.prop); });

            for (const prop of motionTokens) if (prop !== "--duration-reduced") rule.append(postcss.decl({ prop, value: "0s" }));

            if (motionTokens.size === 0) return;

            reduced.append(rule);
            root.append(reduced);
          },
          AtRule: {
            container(query) {
              const params = valueParser(query.params);

              params.walk(node => {
                if (node.type !== "function" || node.value !== "env") return;

                const name = valueParser.stringify(node.nodes).trim();
                const value = queryTokens.get(name);

                if (!value) throw query.error(`Unknown query Token: ${name}`);
                Object.assign(node, { type: "word", value });
              });
              query.params = params.toString();
            },
          },
        },
        {
          postcssPlugin: "roundup-inline-tokens",
          Once(root, { result }) {
            const from = result.opts.from ?? "";

            if (!/\/tokens\.css\?(?:type&)?inline$/.test(from)) return;

            root.walkRules(rule => { if (rule.selector.includes("data-fork-colour")) rule.remove(); });

            if (from.endsWith("?type&inline")) {
              root.walkDecls(declaration => { if (!/^--(?:font|weight|line|letter|terminal)-/.test(declaration.prop)) declaration.remove(); });
              root.walkRules(rule => { if (!rule.nodes.length) rule.remove(); });
            }

            root.walkAtRules("media", media => { if (!media.nodes?.length) media.remove(); });
          },
        },
        {
          postcssPlugin: "roundup-vendor-control-feedback",
          Once(root) {
            root.walkDecls(/^(?:animation|transition)(?:-.+)?$/, declaration => {
              if (!declaration.source?.input.file?.includes("/node_modules/")) return;

              const value = valueParser(declaration.value);

              value.walk(node => {
                if (node.type !== "word") return;

                const dimension = valueParser.unit(node.value);

                if (dimension && (dimension.unit === "ms" || dimension.unit === "s")) node.value = `var(--duration-vendor, ${node.value})`;
              });
              declaration.value = value.toString();
            });
            root.walkRules((rule) => {
              if (!rule.source?.input.file?.includes("/node_modules/")) return;

              const paints = rule.nodes.some(node => node.type === "decl" && /^(?:background(?:-.+)?|border(?:-.+)?|box-shadow|outline(?:-.+)?|--.*(?:background|bg|pressed))$/.test(node.prop));

              const selectors = rule.selectors.filter(selector => {
                const focus = /:focus-visible\b|\[data-focus/.test(selector) || (paints && /(?<!:not\():focus(?:-within)?\b/.test(selector));

                return !focus && !(paints && /:active\b/.test(selector));
              });

              if (selectors.length === 0) rule.remove();
              else rule.selectors = selectors;
            });
          },
        },
        {
          postcssPlugin: "katex-woff2-only",
          AtRule: {
            "font-face"(face) {
              if (!face.source?.input.file?.includes("/katex/")) return;

              face.walkDecls("src", declaration => {
                const sources = declaration.value.split(/,(?![^(]*\))/).filter(source => source.includes("format(\"woff2\")"));

                if (sources.length === 0) throw declaration.error("KaTeX @font-face has no woff2 source");
                declaration.value = sources.join(",");
              });
            },
          },
        },
        {
          postcssPlugin: "radix-colors-prefers-color-scheme",
          Once(root, { AtRule }) {
            for (const node of [...root.nodes]) {
              if ((node.type !== "rule" && node.type !== "atrule") || !node.source?.input.file?.includes("/@radix-ui/colors/")) continue;

              const rules: { selector: string }[] = [];

              if (node.type === "rule") rules.push(node);
              else node.walkRules((rule) => void rules.push(rule));

              const dark = rules.some((rule) => /\.dark\b/.test(rule.selector));


              for (const rule of rules) rule.selector = ":root";

              const explicit = node.clone();

              if (explicit.type === "rule") explicit.selector = `:root[data-mode="${dark ? "dark" : "light"}"]`;
              else explicit.walkRules(rule => { rule.selector = `:root[data-mode="${dark ? "dark" : "light"}"]`; });
              node.after(explicit);

              if (!dark) continue;
              const scoped = new AtRule({ name: "media", params: "(prefers-color-scheme: dark)" });

              node.replaceWith(scoped);
              scoped.append(node);
            }
          },
        },
      ],
    },
  },
  server: { port: Number(process.env.ROUNDUP_DEV_PORT ?? 5173), strictPort: true },
  test: {
    environment: "jsdom",
    ...captureSelection,
    testTimeout: 15_000,
    retry: 1,
    reporters: ["default", ["json", { stdout: true }]],
    css: { include: [/styles\.css/, /tokens\.css/, /buttons\.css/, /xterm\.css/, /src\/ui\/\w+\.css/] },
    sequence: { sequencer: TimedSequencer },
    alias: { "p-retry": fileURLToPath(new URL("./src/testing/immediateRetry.ts", import.meta.url)) },
    setupFiles: ["src/testing/domStubs.ts", "src/testing/ownTempDirs.ts"],
    projects: [
      { test: { name: "webkit-guards", include: webkitGuards, exclude: captureExcludes } },
      {
        test: {
          name: "app",
          include: ["src/**/*.test.{ts,tsx}"],
          exclude: [...configDefaults.exclude, ...webkitGuards, ...heavy, ...browser, ...captureExcludes],
        },
      },
      {
        test: {
          name: "browser",
          include: browser,
          exclude: [...configDefaults.exclude, ...webkitGuards, ...heavy, ...captureExcludes],
          globalSetup: browserSetup,
        },
      },
      {
        test: {
          name: "heavy",
          include: heavy,
          exclude: [...configDefaults.exclude, ...webkitGuards, ...captureExcludes],
          fileParallelism: false,
          sequence: { groupOrder: 1 },
          globalSetup: browserSetup,
        },
      },
    ],
    server: { deps: { inline: [/solid-js/, /@solidjs\/web/, /@excalidraw/] } },
  },
  resolve: {
    conditions: ["browser", "development|production"],
    alias: {
      "@contracts": fileURLToPath(new URL("../../packages/contracts/generated", import.meta.url)),
      "@xterm/addon-ligatures": fileURLToPath(new URL("./node_modules/@xterm/addon-ligatures/lib/addon-ligatures.js", import.meta.url)),
    },
  },
});
