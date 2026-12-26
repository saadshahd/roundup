import { answerOf, type App, type NativeQuestion } from "../app/seam";
import { copy } from "./copy";
import { appSettings, saveAppSettings, type QuestionKey } from "./preferences";

export const isSuppressed = (key: QuestionKey): boolean => appSettings().suppressed.includes(key);

export const suppressQuestion = (key: QuestionKey): Promise<string | null> =>
  isSuppressed(key) ? Promise.resolve(null) : saveAppSettings({ suppressed: [...appSettings().suppressed, key] });

export const askAgain = (key: QuestionKey): Promise<string | null> =>
  saveAppSettings({ suppressed: appSettings().suppressed.filter(each => each !== key) });

export const askOnce = async (app: Pick<App, "ask">, key: QuestionKey, question: Omit<NativeQuestion, "suppressible">): Promise<boolean> => {
  if (isSuppressed(key)) return true;
  const { accepted, suppressed } = answerOf(await app.ask({ ...question, suppressible: copy.dontAskAgain }));

  if (accepted && suppressed) await suppressQuestion(key);

  return accepted;
};
