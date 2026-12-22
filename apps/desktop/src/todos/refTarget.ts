export const refTarget = (url: string) => {
  const parsed = new URL(url);
  const name = decodeURIComponent(parsed.pathname.replace(/^\//, ""));
  const heading = parsed.hash === "" ? null : decodeURIComponent(parsed.hash.slice(1));

  return { name, heading };
};
