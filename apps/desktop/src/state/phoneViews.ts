import type { AppSeam } from "../app/seam";
import { logFailure } from "../app/log";
import { isOneEngineEnabled } from "../terminal/lazyEmulator";

const TOLD = "roundup.phoneViews";

export const syncPhoneViews = async (app: AppSeam): Promise<void> => {
  try {
    const on = isOneEngineEnabled();

    if (!on && localStorage.getItem(TOLD) === null) return;

    await app.rpc("phone.setViews", { on });

    if (on) localStorage.setItem(TOLD, "1");
    else localStorage.removeItem(TOLD);
  } catch (error) {
    logFailure("phone.setViews", error);
  }
};
