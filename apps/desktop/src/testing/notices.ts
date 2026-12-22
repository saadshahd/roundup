import { within } from "@solidjs/testing-library";

/** ui-sdk keeps an empty live region of each role for its announcements, and a drag list keeps dnd-kit's status region; neither holds a notice. */
export const notices = (role: "alert" | "status", scope: HTMLElement = document.body): HTMLElement[] =>
  within(scope).queryAllByRole(role).filter(region => !region.hasAttribute("data-ui-sdk-announcer") && !region.id.startsWith("dnd-kit-announcement") && !(region.matches(".state-mark") && !region.hasAttribute("data-state")));

export const notice = (role: "alert" | "status", scope: HTMLElement = document.body): HTMLElement => {
  const [shown] = notices(role, scope);

  if (!shown) throw new Error(`No ${role} is shown`);

  return shown;
};
