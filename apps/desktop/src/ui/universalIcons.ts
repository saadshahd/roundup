export const UNIVERSAL_ICONS = ["close", "delete", "copy", "more", "expand", "stop"] as const;

export type UniversalIcon = typeof UNIVERSAL_ICONS[number];

export const tipName = (icon: UniversalIcon | undefined, tooltip: string | undefined, label: string | undefined): string | undefined =>
  tooltip ?? (icon ? undefined : label || undefined);
