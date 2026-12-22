import type { AppSeam } from "./app/seam";

const keys = new WeakMap<AppSeam, Promise<string>>();

export const projectKeyOf = (app: AppSeam): Promise<string> => {
  let key = keys.get(app);

  if (!key) {
    key = app.rpc("daemon.ping", null).then(ping => ping.projectKey);
    key.catch(() => keys.delete(app));
    keys.set(app, key);
  }

  return key;
};
