import { cleanup, render, screen } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { renderMarkdown } from "../plain/renderMarkdown";
import { cpuText, MISSING, sizeText } from "../resources/format";
import { ErrorLine } from "./ErrorLine";
import { notice } from "../testing/notices";

afterEach(cleanup);

it("u501_copy_preserves_content", () => {
  const returned = "rename failed: «ünï/cødé» → ~/Docs/a b.md\r\nsecond line";
  render(() => <ErrorLine message={returned} />);
  const alert = notice("alert");
  expect(alert.getAttribute("aria-label")).toBe(returned);
  expect(alert.textContent).toBe("rename failed: «ünï/cødé» → ~/Docs/a b.md");

  expect(renderMarkdown("**Driftech:** see `story/` and ~/Docs/a b.md")).toBe("<p><strong>Driftech:</strong> see <code>story/</code> and ~/Docs/a b.md</p>");

  expect(sizeText(1234567)).toBe("1.2 MB");
  expect(cpuText(37.5)).toBe("38%");
  expect(sizeText(null)).toBe(MISSING);
});
