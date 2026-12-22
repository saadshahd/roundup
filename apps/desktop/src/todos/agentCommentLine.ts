export const agentCommentLine = (body: string): string => {
  const parsed = new DOMParser().parseFromString(body, "text/html");
  parsed.querySelectorAll("details").forEach(fold => fold.remove());

  return (parsed.body.textContent ?? "").split("\n").map(line => line.trim()).find(line => line !== "") ?? "";
};
