import { For, Show } from "solid-js";
import type { Comment } from "@contracts/todo/Comment";
import { copy } from "./copy";
import { Icon } from "../ink/Icon";
import { KindGlyph } from "../ink/KindGlyph";
import { Markdown } from "../plain/Markdown";
import { icons as factIcons } from "../extensions/icons";

type Question = NonNullable<Comment["question"]>;

export const TodoQuestion = (props: { comment: Comment; question: Question; author: string; time: string; answered: string | undefined; disabled: boolean; choose: (choice: string) => void }) => {
  const parts = () => {
    const [first = "", ...rest] = props.comment.body.split("\n");

    return { first, detail: rest.join("\n").trim() };
  };

  return <div class="todo-comment todo-question" data-comment={props.comment.id}>
    <p class="todo-comment-head"><KindGlyph kind={props.question.open ? "needs-you" : "idle"} /><span class="todo-comment-author">{props.author}</span> <time datetime={new Date(props.comment.created_at).toISOString()}>{props.time}</time></p>
    <p class="todo-question-text">{parts().first}</p>
    <Show when={parts().detail !== ""}><Markdown class="todo-comment-body" body={parts().detail} /></Show>
    <Show when={props.question.facts.length > 0}><dl class="todo-facts"><For each={props.question.facts}>{fact => {
      const Fact = factIcons[fact.icon];

      return <div class="todo-fact"><span class="todo-fact-icon"><Fact size={14} aria-hidden="true" /></span><dt class="todo-fact-label">{fact.label}</dt><dd class="todo-fact-value">{fact.value}</dd></div>;
    }}</For></dl></Show>
    <Show when={props.question.open} fallback={<Show when={props.answered}>{chosen => <p class="todo-answered"><Icon name="check" /><span>{copy.answeredWith(chosen())}</span></p>}</Show>}>
      <Show when={props.question.choices.length > 0}><div class="todo-choices" role="group" aria-label={copy.questionChoices}><For each={props.question.choices}>{(choice, at) =>
        <button type="button" data-button={at() === 0 ? "primary" : "quiet"} disabled={props.disabled} onClick={() => props.choose(choice)}>{choice}</button>}</For></div></Show>
    </Show>
  </div>;
};
