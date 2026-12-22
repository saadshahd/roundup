let armed: { method: string; engine: string } | null = null;

export const armStartEngine = (method: string | null, engine: string): void => {
  armed = method && engine ? { method, engine } : null;
};

export const takeStartEngine = (method: string): string | undefined => {
  if (armed?.method !== method) return undefined;
  const { engine } = armed;

  armed = null;

  return engine;
};
