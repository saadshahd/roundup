type Run = (...args: string[]) => Promise<string>;

const walk = ".pad-body [data-walk]";

export const editSteps: string[][] = [
  ["wait", "--fn", `!!document.querySelector("${walk}, .pad-body .ProseMirror[contenteditable=true]")`],
  ["eval", `(() => { const shown = document.querySelector("${walk}"); shown?.closest(".pad-body").querySelector(".pad-head [aria-label=Edit]").click(); return shown !== null; })()`],
  ["wait", "--fn", `!document.querySelector("${walk}") && !!document.querySelector(".pad-body .ProseMirror[contenteditable=true]")`],
];

export const editWalk = async (run: Run) => {
  for (const step of editSteps) await run(...step);
};
