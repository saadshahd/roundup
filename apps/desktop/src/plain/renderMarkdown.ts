import { Marked, type Tokens } from "marked";
import { foldClosing, foldOpening } from "./fold";

const safeTarget = /^(https?:|mailto:|roundup:\/\/|#|\/|\.\/|\.\.\/)/i;

const escaped = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

const attribute = (name: string, value: string) => ` ${name}="${escaped(value)}"`;

const markdown = new Marked({ gfm: true, breaks: false });

markdown.use({
  renderer: {
    html: ({ text }: Tokens.HTML | Tokens.Tag) => escaped(text),
    link({ href, title, tokens }: Tokens.Link) {
      const text = this.parser.parseInline(tokens);

      if (!safeTarget.test(href.trim())) return text;

      return `<a href="${escaped(href)}"${title ? attribute("title", title) : ""} rel="noreferrer noopener" target="_blank">${text}</a>`;
    },
    image: ({ text }: Tokens.Image) => escaped(text),
  },
  extensions: [{
    name: "fold",
    level: "block",
    start: (src: string) => src.match(/^<details>/m)?.index,
    tokenizer(src: string) {
      const lines = src.split("\n");
      const label = foldOpening.exec(lines[0] ?? "")?.[1];

      if (label === undefined) return undefined;
      const end = lines.findIndex((line, at) => at > 0 && foldClosing.test(line));
      const body = lines.slice(1, end).join("\n");

      if (end < 0 || body.includes("<details>")) return undefined;

      return { type: "fold", raw: lines.slice(0, end + 1).join("\n"), label, tokens: this.lexer.blockTokens(body, []) };
    },
    renderer(token: Tokens.Generic) {
      return `<details data-pad-agents><summary>${escaped(String(token["label"]))}</summary>${this.parser.parse(token.tokens ?? [])}</details>`;
    },
  }],
});

const isRow = (line: string) => /^\s*\|.*\|\s*$/.test(line);

const endTables = (body: string): string => {
  let fenced = false;
  let inTable = false;

  return body
    .split("\n")
    .flatMap((line) => {
      if (/^\s*(```|~~~)/.test(line)) fenced = !fenced;

      const ends = !fenced && inTable && line.trim() !== "" && !isRow(line);

      inTable = !fenced && isRow(line);

      return ends ? ["", line] : [line];
    })
    .join("\n");
};

export const renderMarkdown = (body: string): string => markdown.parse(endTables(body), { async: false }).trim();
