export const EVENT_MEANINGS = new Map(Object.entries({
	"plan-ready": "the plan is complete and the work can be built from it",
	"needs-split": "the work is too big for one change and should be split into smaller Todos: first write a Pad linked to this Todo holding JSON `{\"parts\": [{\"title\": \"…\", \"body\": \"…\", \"waitsOn\": [1]}]}`, at least two parts, each waitsOn naming parts listed before it by their place from 1",
	"plan-blocked": "the plan cannot go on without an answer from the owner",
	agreed: "the owner agreed to what you settled together in this talk; report it only once they have said so",
	approve: "the change is right as it stands and can land",
	"request-changes": "the change needs fixes, each citing a changed line",
	"needs-owner": "you are unsure, and the owner should judge the change",
	done: "the step is finished and its change is in the working tree",
	"run-cap": "the run reached its cap before the step was done",
}));

export const REPRO_DONE = "the repro is written and its check fails; give the command that runs the check with --check";
