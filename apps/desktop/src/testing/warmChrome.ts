import { chromePath, openPage } from "./chromePage";

const COLD_REPLY_MS = 120_000;

export default async function warmChrome(): Promise<void> {
  const found = chromePath();

  if (found === undefined) return;

  const started = Date.now();
  const page = await openPage(found, { replyMs: COLD_REPLY_MS });

  await page.close();
  console.log(`Chrome first start: ${Date.now() - started} ms`);
}
