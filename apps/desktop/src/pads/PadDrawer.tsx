import { lazyOnIdle } from "../app/idleChunks";

export const PadDrawer = lazyOnIdle("pad.drawer", () => import("./PadContent").then(module => module.PadDrawer));

export const PadHost = lazyOnIdle("pad.host", () => import("./PadContent").then(module => module.PadHost));
