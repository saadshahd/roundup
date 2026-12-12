import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, it } from "vitest";
import { captureDir } from "../testing/captures";
import { browser, read, url, wait } from "../ui/tabsBrowser";

// PK10 Observer: the three delivery lines (sent, no recipient, failed with Retry) in dark at 1512x950 and 388 px.
it.each([1512, 388])(
  "pk10_delivery_lines_show_sent_nobody_and_failed_with_retry_%s",
  { retry: 0, timeout: 90_000 },
  async (width) => {
    await browser("set", "viewport", String(width), "950");
    await browser("set", "media", "dark");
    await browser("open", url("/src/pads/pk10.html"));
    await wait("document.querySelector('#root').dataset.ready === 'true'");

    expect(
      await read<string[]>(
        "[...document.querySelectorAll('.block-delivery')].map(line => line.firstChild.textContent + (line.querySelector('button') ? ' | ' + line.querySelector('button').getAttribute('aria-label') : ''))",
      ),
    ).toEqual([
      "Sent to Door one",
      "Not sent: no Agent to send to",
      "Not sent: the Daemon refused the Message | Retry",
    ]);

    const dir = captureDir("PK10");

    if (!dir) return;
    await mkdir(dir, { recursive: true });
    await writeFile(
      join(dir, `${width}x950-dark.checks.json`),
      JSON.stringify(await read("window.__checks()")) + "\n",
    );
    await browser("screenshot", join(dir, `${width}x950-dark.png`));
  },
);
