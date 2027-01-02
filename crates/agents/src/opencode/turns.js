const TEXT_MAX = 8192;

export const turns = (signal) => {
  const subagents = new Set();
  let busy = false;
  let texts = [];
  let last = "";

  const mine = (sessionID) => Boolean(sessionID) && !subagents.has(sessionID);

  const born = (sessionID, parentID) => {
    if (parentID) subagents.add(sessionID);
  };

  const text = (sessionID, said) => {
    if (mine(sessionID) && said) texts.push(said);
  };

  const step = (reason) => {
    last = reason === "tool-calls" ? "" : texts.join("\n\n").slice(-TEXT_MAX);
    texts = [];
  };

  const close = () => {
    const said = last;
    texts = [];
    last = "";

    return said;
  };

  const turn = (sessionID, working) => {
    if (working === busy) return;
    busy = working;
    signal(
      busy
        ? { type: "session.status", sessionID, status: "busy" }
        : { type: "session.status", sessionID, status: "idle", text: close() },
    );
  };

  const answered = (type) => (data) => signal({ type, id: data.requestID });

  const anyOneX = {
    "session.created": ({ info }) => born(info?.id, info?.parentID),
    "permission.asked": ({ id }) => signal({ type: "permission.asked", id }),
    "permission.replied": answered("permission.replied"),
    "question.asked": ({ id, questions }) =>
      signal({ type: "question.asked", id, text: questions?.[0]?.question }),
    "question.replied": answered("question.replied"),
    "question.rejected": answered("question.rejected"),
  };

  const mainOneX = {
    "message.part.updated": ({ part }) => {
      if (part?.type === "step-finish") step(part.reason);
    },
    "session.status": ({ sessionID, status }) => turn(sessionID, status?.type !== "idle"),
    "session.idle": ({ sessionID }) => turn(sessionID, false),
    "session.error": ({ sessionID, error }) => {
      if (error?.name === "MessageAbortedError") return;
      signal({ type: "session.error", sessionID, text: error?.data?.message ?? error?.name });
    },
  };

  const job = ({ kind, id, status, command }) => {
    if (kind !== "shell") return;

    signal(status === "running" ? { type: "shell.running", id, command } : { type: "shell.ended", id });
  };

  const mainTwoX = {
    "session.text.ended": (data) => text(data.sessionID, data.text),
    "session.step.ended": ({ finish }) => step(finish),
    "session.step.failed": close,
    "session.execution.interrupted": close,
    "session.execution.started": ({ sessionID }) => {
      close();
      signal({ type: "session.execution.started", sessionID });
    },
    "session.execution.succeeded": ({ sessionID }) =>
      signal({ type: "session.execution.succeeded", sessionID, text: close() }),
    "session.execution.failed": ({ sessionID, error }) =>
      signal({ type: "session.execution.failed", sessionID, text: error?.message }),
  };

  return {
    mine,
    born,
    text,
    oneX: ({ type, properties }) => {
      anyOneX[type]?.(properties);

      if (mine(properties?.sessionID)) mainOneX[type]?.(properties);
    },
    twoX: ({ type, data }) => {
      if (type === "session.created") born(data.sessionID, data.parentID);

      if (type === "experimental.job.updated") job(data.info);

      if (mine(data?.sessionID)) mainTwoX[type]?.(data);
    },
    ready: () => {
      if (!busy) signal({ type: "session.status", status: "idle" });
    },
  };
};
