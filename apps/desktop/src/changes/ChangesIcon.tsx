import { createEffect, Show, untrack } from "solid-js";
import { provideFocusTarget } from "../keys/focus";
import { activationSource } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import { IconButton } from "../ui/IconButton";
import { Icon } from "../ink/Icon";
import { fileReadWhy } from "../app/refusalCopy";
import { copy } from "./copy";
import { ownedCount } from "./owned";
import "./styles.css";

export const ChangesIcon = (props: { id: string }) => {
  const { owned, rail, showView, hasView } = useConnectedProject();

  const id = untrack(() => props.id);

  owned.watch(id);
  const read = () => owned.read(id);
  const count = () => ownedCount(read());
  let button: HTMLElement | undefined;

  provideFocusTarget(`changes.icon.${id}`, () => button);
  const title = () => `${copy.reviewChanges}: `;

  const told = () => hasView("changes") && rail.selected() === id;

  createEffect(read, (next) => {
    if (next?.failure && untrack(told)) return;

    if (next?.failure) rail.commandFailure.show(`${title()}${fileReadWhy(next.failure, copy.folderGone(rail.nodes.find(node => node.id === id)?.name ?? ""))?.words ?? next.failure}`, null, "rail", () => { void owned.refresh(id); });
    else if (next && untrack(() => rail.commandFailure.message())?.startsWith(title())) rail.commandFailure.clear();
  });

  return <Show when={count() > 0}>
    <IconButton class="changes-icon" ref={element => { button = element; }} aria-label={copy.changedFiles(count())} onKeyDown={(press) => press.stopPropagation()} onClick={(click) => {
      click.stopPropagation();

      if (rail.selected() !== id) rail.select(id);
      showView("changes", activationSource(click));
    }}>
      <Icon name="branch" />
    </IconButton>
  </Show>;
};
