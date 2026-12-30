import { cleanup, render } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { MarkGlyph } from "./path";

afterEach(cleanup);

it("epb1_hum_marks_do_not_share_the_jira_mark_class", () => {
  const { container } = render(() => <MarkGlyph mark="done" />);
  const glyph = container.querySelector("[data-mark='done']");

  expect(glyph).not.toBeNull();
  expect(glyph?.classList.contains("panel-mark")).toBe(false);
  expect(glyph?.classList.contains("panel-path-mark")).toBe(true);
});
