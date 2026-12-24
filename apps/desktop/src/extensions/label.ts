export const extensionLabel = (name: string): string => {
  const [first = ""] = name;

  return first.toLocaleUpperCase() + name.slice(first.length);
};
