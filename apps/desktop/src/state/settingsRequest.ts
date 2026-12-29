type Listener = (extensionDir: string) => void;

const listeners = new Set<Listener>();

export const requestExtensionSettings = (dir: string): void => { for (const listener of listeners) listener(dir); };

export const onExtensionSettingsRequest = (listener: Listener): (() => void) => {
  listeners.add(listener);

  return () => { listeners.delete(listener); };
};
