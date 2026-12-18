// Builds the Pad's statechart block from the checker's merged chart (small/out/chart.mmd) and report.
import { readFileSync } from "node:fs";
const mmd = readFileSync(new URL("./small/out/chart.mmd", import.meta.url), "utf8");
const report = readFileSync(new URL("./out/report.md", import.meta.url), "utf8");
const states = [...mmd.matchAll(/^\s+(s\d+) : (.+)$/gm)].map(([, id, label]) => ({ id, label }));
const start = mmd.match(/\[\*\] --> (s\d+)/)[1];
const steps = [...mmd.matchAll(/^\s+(s\d+) --> (s\d+) : (.+)$/gm)].map(([, from, to, label]) => ({ from, to, label }));
const valuesOf = (label) => ({
  Board: label.startsWith("Board shut") ? "shut" : "open",
  "Note being written": /Writing|being written/.test(label) ? "yes" : "no",
  "Notes waiting": /notes kept|ready|failed/.test(label) ? "yes" : "no",
  "Note hidden with its shape": /hidden/.test(label) ? "yes" : "no",
  "On their way": /Sending|on their way/.test(label) ? "yes" : "no",
});
const rules = [
  { id: "NoteKept", name: "A note leaves only when you remove it or the Agent gets it; Undo of a shape delete brings it back" },
  { id: "SentOnce", name: "The Agent never gets the same note twice" },
  { id: "TypingKept", name: "Closing the Board never throws away a note you are typing" },
  { id: "GoesWithShape", name: "A note whose shape is deleted never goes out in a send" },
].map((r) => ({ ...r, verdict: new RegExp(`\\| ${r.id} \\| holds`).test(report) ? "holds" : "broken" }));
const distinct = report.match(/saw (\d+) distinct states/)[1];
console.log(JSON.stringify({
  summary: "How a note goes from a shape on the Board to the Agent, with the bottom handle as the only close; deleting a shape hides its note and Undo brings both back.",
  writtenBy: "Board Full-Height Annotate Prototype",
  rules,
  states: states.map((s) => ({ ...s, values: valuesOf(s.label), breaks: [] })),
  start,
  steps,
  stopped: `Checked every order of events for up to 2 notes and 3 sends (${distinct} states); drawn for 1 note and 2 sends. Typing is hidden: it never moves the chart.`,
}, null, 1));
