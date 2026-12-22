import original from "../../node_modules/p-retry/index.js";

let real = false;

export const useRealBackoff = (): void => { real = true; };

const pRetry: typeof original = (run, options) => original(run, real ? options : { ...options, minTimeout: 0, maxTimeout: 0 });

export default pRetry;
