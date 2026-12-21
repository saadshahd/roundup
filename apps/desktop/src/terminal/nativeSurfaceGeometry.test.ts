import { afterEach, describe, expect, it } from "vitest";
import tokens from "../tokens.css?raw";
import styles from "./styles.css?raw";
import { createNativeDom } from "./nativeSurfaceGeometry";

describe("GT28", () => {
  afterEach(() => { document.head.innerHTML = ""; document.body.innerHTML = ""; });

  it("gt28_the_sentinel_paints_no_caret", () => {
    const style = document.createElement("style");

    style.textContent = tokens + styles;
    document.head.append(style);

    const { element, sentinel } = createNativeDom("t-caret", "Terminal");

    document.body.append(element);

    const caret = getComputedStyle(sentinel).caretColor;
    const token = /^var\((--[\w-]+)\)$/.exec(caret)?.[1];
    const resolved = token ? getComputedStyle(document.documentElement).getPropertyValue(token).trim() : caret;

    expect(["transparent", "rgba(0, 0, 0, 0)"]).toContain(resolved);
  });
});
