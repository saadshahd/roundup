export const LIMIT_MS = 5000;

export type Question =
  | { readonly kind: "yesNo"; readonly id: string; readonly ask: string }
  | {
      readonly kind: "choice";
      readonly id: string;
      readonly ask: string;
      readonly options: readonly string[];
    }
  | { readonly kind: "score"; readonly id: string; readonly ask: string };

export interface Frame {
  readonly id: string;
  readonly point: string;
  readonly state: string;
  readonly questions: readonly Question[];
}

export type Answer =
  | {
      readonly kind: "yesNo";
      readonly id: string;
      readonly yes: number;
      readonly confidence: number;
    }
  | {
      readonly kind: "choice";
      readonly id: string;
      readonly probabilities: Record<string, number>;
      readonly confidence: number;
    };

export const within = <T>(work: Promise<T>, ms: number): Promise<T> =>
  new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error(`no answer in ${ms / 1000} seconds`)),
      ms,
    );

    work.finally(() => clearTimeout(timer)).then(resolve, reject);
  });
