import { mountPick } from "./pickBlock";
import "../sheets";
import "../buttons.css";

const host = document.getElementById("root");

if (!host) throw new Error("Pick observer host missing");

const table = "| | |\n|---|---|\n| one | 1 |\n| two | 2 |\n| three | 3 |\n| four | 4 |";

const option = (caption: string) => `--- ${caption}\n${table}`;

const text = [
  option("A. One by one: Tom, then Aisha, then Ben"),
  option("B. You pick: ask or persuade one person"),
  option("C. All at once: one line, three replies"),
].join("\n");

const block = document.createElement("div");

block.className = "pad-body";

host.appendChild(block);

mountPick(() => new Map(), () => {})(block, { text, readonly: true, replace: () => {} });

host.dataset.ready = "true";
