import "./ProjectOpening.css";
import { coreFailureText } from "../coreFailure";
import { createEffect, createSignal, Show, untrack } from "solid-js";
import { Dialog } from "../ui/Dialog";
import { queueFocus } from "../keys/focus";
import type { ProjectsState } from "../state/projects";
import { outcomeOf, RpcError, type ProjectRequest, type ActionReply, type AppSeam } from "../app/seam";
import { applied } from "../app/pending";
import { withAppSettings } from "../settings/preferences";
import { copy } from "./copy";

type Confirmation =
  | { kind: "confirmation"; request: ProjectRequest; sourceName: string; choose: (open: boolean) => void }
  | { kind: "opening"; request: ProjectRequest }
  | { kind: "failure"; request: ProjectRequest; message: string; unknown: boolean; dismiss: () => void };

type TodoRequest = Extract<ProjectRequest, { method: "project.todoUpdate" | "project.todoAssign" }>;

const isTodoRequest = (request: ProjectRequest): request is TodoRequest =>
  request.method === "project.todoUpdate" || request.method === "project.todoAssign";

const finish = async (projects: ProjectsState, forProject: (path: string) => AppSeam, request: ProjectRequest, path: string, signal: AbortSignal, lost: () => ActionReply): Promise<ActionReply> => {
  if (!isTodoRequest(request)) return { jsonrpc: "2.0", id: request.id, result: { path } };
  const target = await projects.opened(path);

  if (!target || signal.aborted) return lost();
  const calls = withAppSettings(forProject(target.path), () => false);

  const call = () => request.method === "project.todoUpdate"
    ? applied(() => calls.rpc("todo.update", { id: request.params.id, title: request.params.title, body: request.params.body }))
    : applied(() => calls.rpc("todo.assign", { id: request.params.id, owner: request.params.owner }));

  try {
    const result = await call();

    return signal.aborted ? lost() : { jsonrpc: "2.0", id: request.id, result };
  } catch (error) {
    if (!(error instanceof Error)) throw error;

    return signal.aborted ? lost() : { jsonrpc: "2.0", id: request.id, error: { code: error instanceof RpcError ? error.code : -32603, message: error.message } };
  }
};

export const createProjectOpening = (projects: ProjectsState, forProject: (path: string) => AppSeam) => {
  const [pending, setPending] = createSignal<Confirmation[]>([]);

  const recordMachine = async (request: ProjectRequest, path: string, known: boolean) => {
    if (request.method !== "project.open" || request.params.machine === undefined) return;

    try {
      await withAppSettings(forProject(path), () => false).rpc("project.setMachine", { machine: request.params.machine });
    } catch (failure) {
      if (!known) await projects.close(path);

      throw failure;
    }
  };

  const showFailure = (request: ProjectRequest, message: string, unknown: boolean, signal: AbortSignal) => {
    if (signal.aborted) return;

    setPending(all => [...all, {
      kind: "failure", request, message, unknown,
      dismiss: () => setPending(all => all.filter(item => item.request !== request)),
    }]);
  };

  const causes = (request: ProjectRequest, error: Error, created: { path: string; id: string; stage: "start" } | undefined) => {
    const retained = error instanceof RpcError && error.data?.kind === "start-failed" ? error.data : undefined;
    const partial = created ?? (retained ? { ...retained, stage: copy.projectStartStage } : undefined);
    const cause = coreFailureText(retained?.cause ?? error.message);

    return {
      resultCause: partial ? copy.projectStartFailed(partial.path, partial.id, partial.stage, cause) : cause,
      message: partial && request.method === "project.start" ? copy.projectStartRecovery(request.params.name, partial.stage, cause) : cause,
    };
  };

  const failed = (request: ProjectRequest, error: Error, created: { path: string; id: string; stage: "start" } | undefined, signal: AbortSignal): ActionReply => {
    const answered = (failure: { code: number; message: string }): ActionReply => ({ jsonrpc: "2.0", id: request.id, error: failure });

    if (created && request.method === "project.start" && outcomeOf(error) === "unknown") {
      showFailure(request, copy.projectStartUnknown(request.params.name), true, signal);

      return answered({ code: -32004, message: copy.projectStartUnknownReply(created.path, created.id) });
    }

    if (!(error instanceof Error)) throw error;

    const { message, resultCause } = causes(request, error, created);

    showFailure(request, message, false, signal);

    return answered({ code: error instanceof RpcError ? error.code : -32603, message: copy.openProjectRecovery(request.params.path, resultCause) });
  };

  const start = async (request: Extract<ProjectRequest, { method: "project.start" }>, path: string, sourceName: string, signal: AbortSignal, lost: () => ActionReply, onCreated: (created: { path: string; id: string; stage: "start" }) => void): Promise<ActionReply> => {
    const { id, params: { source, kind, name, prompt, agent } } = request;
    const target = await projects.opened(path);

    if (!target || signal.aborted) return lost();
    const calls = withAppSettings(forProject(target.path), () => false);
    const start_attribution = { project: source, project_name: sourceName, agent: agent.id, agent_name: agent.name };

    const node = await {
      agent: () => calls.rpc("agent.spawn", { cwd: path, parent: null, name, prompt, model: null, effort: null, start_attribution }),
      workstream: () => calls.rpc("rail.createWorkstream", { name, parent: null, start_attribution }),
      mode: () => calls.rpc("agent.createMode", { name, prompt, start_attribution }),
    }[kind]();

    onCreated({ path, id: node.id, stage: "start" });
    const launch = { agent: null, workstream: () => calls.rpc("rail.startDoor", { id: node.id, prompt }), mode: () => calls.rpc("agent.restartMode", { id: node.id, request: `project-start:${id}` }) }[kind];

    if (launch) {
      if (signal.aborted) return lost();
      await launch();
    }

    if (signal.aborted) return lost();

    return { jsonrpc: "2.0", id, result: { path, kind, id: node.id } };
  };

  const answer = async (request: ProjectRequest, signal: AbortSignal): Promise<ActionReply> => {
    const { id, params } = request;
    const reply = (error: { code: number; message: string }): ActionReply => ({ jsonrpc: "2.0", id, error });
    const lost = () => reply({ code: -32004, message: copy.openConnectionLost(params.path) });

    if (signal.aborted) return lost();
    let created: { path: string; id: string; stage: "start" } | undefined;

    try {
      const source = await projects.opened(params.source);

      if (!source) return lost();
      const known = await projects.opened(params.path);

      if (signal.aborted) return lost();

      if (!known) {
        const allowed = await new Promise<boolean>(resolve => {
          const choose = (open: boolean) => {
            signal.removeEventListener("abort", abort);
            setPending(all => open ? all.map(item => item.request === request ? { kind: "opening", request } : item) : all.filter(item => item.request !== request));
            resolve(open);
          };

          const abort = () => choose(false);
          signal.addEventListener("abort", abort, { once: true });
          setPending(all => [...all, { kind: "confirmation", request, sourceName: source.name, choose }]);
        });

        if (signal.aborted) return lost();

        if (!allowed) return reply({ code: -32002, message: copy.openRefused(params.path) });
      }

      if (signal.aborted) return lost();

      const opened = await projects.openRequested(params.path);

      if (signal.aborted) return lost();

      await recordMachine(request, opened.path, Boolean(known));

      if (request.method === "project.start") return await start(request, opened.path, source.name, signal, lost, stage => { created = stage; });

      return await finish(projects, forProject, request, opened.path, signal, lost);
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      return failed(request, error, created, signal);
    } finally {
      setPending(all => all.filter(item => item.request !== request || item.kind === "failure"));
    }
  };

  return { pending: () => pending()[0], answer };
};

export const ProjectOpening = (props: { opening: ReturnType<typeof createProjectOpening> }) => {
  let returnFocus: HTMLElement | null = null;
  let footer: HTMLElement | undefined;

  createEffect(() => {
    const pending = props.opening.pending();
    const focused = document.activeElement;

    return pending && focused instanceof HTMLElement && focused !== document.body && !focused.closest('[role="dialog"]') ? focused : null;
  }, focused => { if (focused) returnFocus = focused; });

  return <Dialog.Root finalFocusEl={() => returnFocus?.isConnected && returnFocus.checkVisibility() ? returnFocus : document.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')} open={props.opening.pending() !== undefined} instant onOpenChange={details => {
    const pending = props.opening.pending();

    if (details.open || !pending) return;

    if (pending.kind === "confirmation") pending.choose(false);
    else if (pending.kind === "failure") pending.dismiss();
  }}>
    <Show when={props.opening.pending()}>{pending => {
      const confirmation = () => { const current = pending();

 return current.kind === "confirmation" ? current : undefined; };

      const failure = () => { const current = pending();

 return current.kind === "failure" ? current : undefined; };

      return <Dialog.Content class="app-dialog-form project-opening">
        <Dialog.Title>{failure()?.unknown ? copy.openProjectUnknown : pending().kind === "failure" ? copy.openProjectFailed : copy.openProjectTitle}</Dialog.Title>
        <Dialog.Description>
          <Show when={confirmation()} fallback={<Show when={failure()}>{failure => <>{failure().message}{failure().unknown ? "" : ` ${copy.openProjectRetry}`}</>}</Show>}>
            {confirmation => untrack(() => copy.openProjectQuestion(confirmation().request.params.agent?.name ?? copy.openUser, confirmation().sourceName))}
          </Show>
          <span class="project-opening-path">{pending().request.params.path}</span>
        </Dialog.Description>
        <footer class="app-dialog-actions" ref={element => { footer = element; }}>
          <Show when={confirmation()} keyed fallback={<Show when={failure()}><button type="button" data-button="quiet" onClick={() => failure()?.dismiss()}>{copy.close}</button></Show>}>{confirmation => {
            const focused = footer && document.activeElement instanceof HTMLElement ? Array.prototype.indexOf.call(footer.children, document.activeElement) : -1;
            const keep = (index: number) => (button: HTMLButtonElement) => { if (focused === index) queueFocus(() => button.focus()); };

            return <>
              <button type="button" data-button="quiet" ref={keep(0)} onClick={() => confirmation.choose(false)}>{copy.refuseProject}</button>
              <button type="button" data-button="primary" ref={keep(1)} onClick={() => confirmation.choose(true)}>{copy.openProjectChoice}</button>
            </>;
          }}</Show>
        </footer>
      </Dialog.Content>;
    }}</Show>
  </Dialog.Root>;
};
