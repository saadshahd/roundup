import type { AppSeam } from "../app/seam";

export const askGuess = async (app: AppSeam): Promise<string | null> => {
  try {
    return (await app.rpc("ask.guess", null)).text;
  } catch {
    return null;
  }
};
