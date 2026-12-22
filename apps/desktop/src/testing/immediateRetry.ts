import original from "../../node_modules/p-retry/index.js";

let real = false;

/** The backoff waits of `retryRead` are proven once, with fake timers; every other test retries without waiting. */
export const useRealBackoff = (): void => { real = true; };

/** `p-retry` for the web tests, aliased in `vite.config.ts`. */
const pRetry: typeof original = (run, options) => original(run, real ? options : { ...options, minTimeout: 0, maxTimeout: 0 });

export default pRetry;
