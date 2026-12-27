import { createEffect, createMemo, createSignal, type Accessor } from "solid-js";
import type { AppSeam } from "../app/seam";
import { writeText } from "../app/clipboard";
import { createCopyFeedback } from "../ui/CopyButton";

export const createQueryCopy = (app: AppSeam, text: Accessor<string>, revision: Accessor<string | null>) => {
  const feedback = createCopyFeedback();
  const [copyFailure, setCopyFailure] = createSignal<{ revision: string | null } | null>(null);

  createEffect(createMemo(() => JSON.stringify([text(), revision()])), feedback.reset);

  createEffect(() => [copyFailure(), revision()] as const, ([failure, now]) => {
    if (failure && failure.revision !== now) setCopyFailure(null);
  });

  const copyQuery = () => {
    const copiedRevision = revision();
    const query = text();

    return feedback.run(() => writeText(app, query), () => {
      if (copiedRevision === revision()) setCopyFailure(null);
    }, () => {
      if (copiedRevision === revision()) setCopyFailure({ revision: copiedRevision });
    });
  };

  return { copied: feedback.copied, copyFailure, dismissCopyFailure: () => setCopyFailure(null), copyQuery };
};
