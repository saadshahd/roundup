import { it } from "vitest";
import { captureDir } from "../testing/captures";
import { read, wait } from "../ui/tabsBrowser";
import { capture, load, newer, richPadInitialization } from "./u3756Browser";

for (const choice of ["drawer", "ask", "rail"]) {
  it.skipIf(!captureDir("U3756b"))(`u3756b_older_appearance_captures_${choice}`, async () => {
    await load(choice === "rail" ? "tree-40" : "empty-project");
    await newer(choice);
    await read(`window.arrive()`);
    await wait(`!!document.querySelector('.pane-screen .xterm')`);
    await capture("U3756b", choice);
  }, 90_000);
}

it("u3756b_rich_pad_initialization_yields", () => richPadInitialization(true), 90_000);
