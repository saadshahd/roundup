import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  map: sharedCopy.map,
  close: sharedCopy.close,
  crumbs: "Map location",
  reading: "Reading the Project…",
  readFailed: (error: string) => `Could not read the Project; the reason is ${error}.`,
  switches: { metric: "Size by", lens: "Group by" },
  metrics: { lines: "Lines", files: "Files" },
  lenses: { folders: "Folders", kinds: "Kinds" },
  kinds: { code: "Code", tests: sharedCopy.tests, docs: "Docs", config: "Build and config", styling: "Styling", data: "Data", scripts: "Scripts", media: "Media", vendored: "Vendored", generated: sharedCopy.generated, other: "Other" },
  describe: (count: number) => `Describe ${count} ${count === 1 ? "folder" : "folders"}`,
  describeTitle: "Describe folders",
  describePrompt: "Prompt for the Agent",
  agentPrompt: (project: string, folders: readonly string[]) => `Describe ${folders.length === 1 ? "this 1 folder" : `these ${folders.length} folders`} of ${project} in one line each, so the Project map shows what each one holds:

${folders.map(folder => `- ${folder}`).join("\n")}

For each folder, read its files, then write one sentence under 100 characters that says what it holds:
- If a mod.rs, lib.rs or main.rs sits in the folder, or a <folder name>.rs beside it, make the sentence that file's first \`//!\` line.
- Otherwise, if the folder has a README.md, make the sentence its first line after the title.
- Otherwise, create a README.md in the folder holding only the sentence.

Change nothing else, then land your change.`,
  cancel: sharedCopy.cancel,
  startAgent: "Start Agent",
  starting: sharedCopy.starting,
  smaller: (count: number) => `+${count} smaller`,
  lines: (count: number) => `${count.toLocaleString("en-US")} ${count === 1 ? sharedCopy.lineOne : sharedCopy.lineMany}`,
  files: (count: number) => `${count.toLocaleString("en-US")} ${count === 1 ? sharedCopy.fileOne : sharedCopy.fileMany}`,
};
