import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { seedApp } from "../testing/seeds";
import tokenCss from "../tokens.css?raw";
import appCss from "../styles.css?inline";
import buttonsCss from "../buttons.css?inline";
import "./styles.css";

const shell = (() => {
  const sheet = document.createElement("style");
  sheet.textContent = `${tokenCss}\n${appCss}\n${buttonsCss}`;

  return sheet;
})();

afterEach(() => {
  shell.remove();
  cleanup();
});

const mount = async (seed: "tree-40" | "daemon-exits") => {
  document.head.prepend(shell);
  const controls = seedApp(seed, Date.now());
  render(() => <App app={controls.app} reducedMotion={() => true} clock={Date.now} />);
  await found(() => document.querySelector("[role=treeitem]"));

  return controls;
};

const found = <T extends Element>(look: () => T | null | undefined): Promise<T> =>
  waitFor(() => {
    const element = look();

    if (!element) throw new Error("not rendered yet");

    return element;
  });

describe("u133 click targets", () => {

  it("u133_a_disabled_button_is_aria_disabled_and_not_disabled", async () => {
    const controls = await mount("daemon-exits");
    controls.app.exitDaemon({ code: 1 });
    await waitFor(() => expect(document.querySelectorAll('button[aria-disabled="true"]').length).toBeGreaterThan(0));

    for (const el of document.querySelectorAll('button[aria-disabled="true"]')) expect(el.hasAttribute("disabled"), el.textContent ?? "").toBe(false);
  });
});
