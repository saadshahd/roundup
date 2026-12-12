export const FILE_KINDS = ["code", "tests", "docs", "config", "styling", "data", "scripts", "media", "vendored", "generated", "other"] as const;

export type FileKind = (typeof FILE_KINDS)[number];

const [code, tests, docs, config, styling, data, scripts, media, vendored, generated, other] = FILE_KINDS;

const TEST_FOLDERS = new Set(["tests", "test", "__tests__", "__snapshots__", "spec", "e2e", "fixtures", "testing", "observers"]);

const MEDIA = new Set(["png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "icns", "pdf", "mp4", "mov", "webm", "mp3", "wav", "ttf", "otf", "woff", "woff2"]);

const STYLING = new Set(["css", "scss", "less"]);

const CONFIG_NAMES = new Set(["package.json", "tsconfig.json", "biome.json", "justfile", "makefile", "dockerfile", "cargo.toml", "cargo.lock", "pnpm-workspace.yaml", "rust-toolchain.toml", ".gitignore", ".gitattributes", ".editorconfig", ".npmrc", ".prettierrc", ".oxlintrc.json"]);

const CONFIG = new Set(["toml", "yaml", "yml", "lock", "ini", "plist", "entitlements"]);

const DOCS = new Set(["md", "mdx", "txt", "rst", "adoc"]);

const SCRIPTS = new Set(["sh", "bash", "zsh", "py", "rb", "pl"]);

const DATA = new Set(["json", "jsonl", "ndjson", "csv", "tsv", "sql", "tla", "cfg", "snap", "xml"]);

const CODE = new Set(["rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "go", "swift", "kt", "java", "c", "h", "m", "mm", "html", "vue", "svelte"]);

const isConfig = (name: string, extension: string, folders: string[]) =>
  CONFIG_NAMES.has(name) || CONFIG.has(extension) || name.includes(".config.") || folders[0] === ".github" || (folders.length === 0 && name.startsWith("."));

const isTest = (name: string, folders: string[]) =>
  folders.some(folder => TEST_FOLDERS.has(folder)) || /[._-](test|spec)s?\./.test(name) || name.endsWith("tests.rs") || name.startsWith("test_");

/** A file's kind, read from its path alone and ignoring case; the first matching rule wins (PM3c). */
export const kindOf = (path: string): FileKind => {
  const segments = path.toLowerCase().split("/");
  const name = segments.pop() ?? "";
  const dot = name.lastIndexOf(".");
  const extension = dot < 0 ? "" : name.slice(dot + 1);

  if (segments.some(folder => folder === "vendor" || folder === "node_modules")) return vendored;

  if (segments.includes("generated")) return generated;

  if (isTest(name, segments)) return tests;

  if (MEDIA.has(extension)) return media;

  if (STYLING.has(extension)) return styling;

  if (isConfig(name, extension, segments)) return config;

  if (DOCS.has(extension)) return docs;

  if (SCRIPTS.has(extension)) return scripts;

  if (DATA.has(extension)) return data;

  if (CODE.has(extension)) return code;

  return other;
};
