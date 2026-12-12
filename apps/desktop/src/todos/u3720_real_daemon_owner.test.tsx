import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, it } from "vitest";
import { captureDir } from "../testing/captures";
import type { CreateParams } from "@contracts/todo/CreateParams";
import type { Actor } from "@contracts/Actor";
import { startRealDaemon } from "../testing/realDaemonFixture";
import { createServedApp } from "../testing/realSeam";
import { openLane, type LaneBrowser } from "./laneBrowser";
import { editWalk } from "../pads/editWalkBrowser";

const openHistory = async (lane: LaneBrowser, selector: string) => {
  // Blurring the body editor moves the controls, so focus the disclosure before activating it.
  await lane.until(`!!document.querySelector('${selector}')`);
  await lane.browser("focus", selector);
  await lane.until(`document.activeElement?.matches('${selector}')`);
  await lane.browser("press", "Enter");
};

// A deterministic vendor child reads only delivered Auto Messages and answers through the public CLI as its Door.
const door = `import json,os,re,subprocess,sys,time
rup,target=sys.argv[1:];sys.stderr=open(target+'.log','w',buffering=1);ident=os.environ['ROUNDUP_AGENT'];seen=set();end=time.monotonic()+90
def call(*args):
 p=subprocess.run([rup,*args,'--json'],capture_output=True,text=True,timeout=10)
 assert p.returncode==0,(args,p.stderr)
 return json.loads(p.stdout)
while time.monotonic()<end:
 for m in call('message','list','--to',ident,'--status','delivered'):
  match=re.search(r'Todo #(\\d+):',m['body'])
  if not match or m['id'] in seen:continue
  seen.add(m['id'])
  call('todo','assign',match[1],'--owner',open(target).read())
 time.sleep(.1)
`;

// The Editable keeps the title field mounted and hides it by visibility outside an edit.
const titleEditing = "!!document.querySelector('.todo-detail-title textarea[aria-label=Title]')?.checkVisibility({visibilityProperty:true})";

// U3311 names a real Daemon and pointer/clock observer; the fake vendor never supplies App or Todo success facts.
it.skipIf(Boolean(captureDir("U4698e")) && !captureDir("U3311"))("u3311_real_daemon_delegate_board", async () => {
  const scratch = await mkdtemp(join(tmpdir(), "u3311-"));
  const target = join(scratch, "owner.json");

  const real = await startRealDaemon({
    FAKE_CLAUDE_DOOR_PROCESS: JSON.stringify(["python3", "-c", door, resolve("../../target/debug/rup"), target]),
    FAKE_CLAUDE_PROMPT_LOG: join(scratch, "prompts.jsonl"),
    FAKE_CLAUDE_LAUNCH_LOG: join(scratch, "launches.jsonl"),
  }, true);

  const lane = await openLane(1512, "dark", "u3311-delegate-board", false, null);
  const app = createServedApp(real.base);
  const me: Actor = { kind: "user", id: "you", parent: null };
  const actor = (id: string): Actor => ({ kind: "agent", id, parent: null });
  const row = (id: number) => `.shelf [data-todo="${id}"] .todo-row-button`;
  const group = (id: string) => `.shelf [data-shelf-group="${id}"]`;
  const focus = (id: number) => lane.evaluate(`document.querySelector('${row(id)}').focus()`);
  const key = (key: string, code = key) => lane.evaluate(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:${JSON.stringify(key)},code:${JSON.stringify(code)},bubbles:true,cancelable:true}))`);
  const point = (selector: string) => lane.evaluate<{ x: number; y: number }>(`(() => {const el=document.querySelector(${JSON.stringify(selector)});el.scrollIntoView({block:'nearest'});const b=el.getBoundingClientRect();return {x:Math.round(b.left+b.width/2),y:Math.round(b.top+b.height/2)};})()`);
  const expected = new Map<number, string>();
  const saved = new Map<number, { title: string; body: string }>();
  let homeId: string;
  const lostFocus: number[] = [];

  const capture = async (step: string) => {
    for (const id of ["U3308", "U3311", "T4902"]) {
      await lane.capture(id, step);
      const dir = captureDir(id);

      if (dir) await writeFile(join(dir, `${step}.observer.json`), JSON.stringify(await lane.evaluate("({focus:document.activeElement?.outerHTML, scrollBeforeAuto:window.__scroll, scrollAfterAuto:window.__scrollAfterAuto, text:[...document.querySelectorAll('.todos-tab,.todo-detail')].map(el=>el.innerText)})")) + "\n");
    }
  };

  const observe = async (id: number, to: string) => {
    await lane.until(`document.querySelector('${row(id)}')?.closest('[data-shelf-group]')?.dataset.shelfGroup === ${JSON.stringify(to)}`);
    expect((await app.rpc("todo.list", null)).find(todo => todo.id === id)).toMatchObject({ id, home: homeId, title: saved.get(id)?.title, owner: to === "me" ? me : actor(to) });
    expect((await app.rpc("todo.get", { id })).body).toBe(saved.get(id)?.body);

    if (await lane.evaluate("document.activeElement === document.body")) lostFocus.push(id);

    expected.set(id, to);
  };

  try {
    const home = await app.rpc("rail.createWorkstream", { name: "Release", parent: null, order: { kind: "work", ask: "Prepare the release", limits: [] } });
    await app.rpc("workstream.setAuto", { id: home.id, auto: false }); // A7718: these assert the Door's own turns
    homeId = home.id;
    const agents: { id: string }[] = [];

    for (const name of ["Writer", "Builder", "Reviewer", "Empty destination"]) agents.push(await app.rpc("agent.spawn", { cwd: real.dir, prompt: "Wait for assigned work", parent: home.id, name }));
    await writeFile(target, JSON.stringify(actor(agents[0]!.id)));
    await app.rpc("rail.startDoor", { id: home.id });
    const made = [];

    for (const [name, owner] of [["Prepare notes", me], ["Check links", actor(agents[0]!.id)], ["Compile release", actor(agents[1]!.id)], ["Review changes", actor(agents[2]!.id)], ["Pointer hand-off", null], ["Number hand-off", me], ["Arrow hand-off", me], ["Automatic hand-off", null]] as const) {
      const params: CreateParams = { title: name, body: null, blockers: null };

      if (owner) params.owner = owner;

      const todo = await app.rpc("todo.create", params);

      await app.rpc("todo.move", { id: todo.id, home: home.id });
      made.push(todo);
      saved.set(todo.id, { title: todo.title, body: todo.body });
    }

    const done = await app.rpc("todo.create", { title: "Published release notes", body: "Completed work", blockers: null, owner: me });
    await app.rpc("todo.move", { id: done.id, home: home.id });
    await app.rpc("todo.complete", { id: done.id });
    const video = captureDir("U3311");

    if (video) {
      await mkdir(video, { recursive: true });
      await lane.browser("record", "start", join(video, "hand-offs.webm"), `${real.base}/harness.html?view=workstreams&items=1&daemon=1`);
    } else await lane.browser("open", `${real.base}/harness.html?view=workstreams&items=1&daemon=1`);
    await lane.browser("set", "viewport", "1512", "950");
    await lane.browser("set", "media", "dark");
    await lane.until("matchMedia('(prefers-color-scheme: dark)').matches && !!document.querySelector('#shelf-tab-todos')");
    await lane.browser("focus", `.rail-row[data-id="${home.id}"]`);
    await lane.until(`document.activeElement?.matches('.rail-row[data-id="${home.id}"]')`);
    await lane.browser("press", "Enter");
    await lane.until(`!!document.querySelector('.rail-row[data-id="${home.id}"][data-selected]')`);
    await lane.evaluate("(() => {const tab=document.querySelector('#shelf-tab-todos');if(tab.getAttribute('aria-expanded')!=='true')tab.click();return true;})()");
    await lane.until(`!!document.querySelector('${group("unassigned")}')`);
    await lane.evaluate(`(() => {const g=document.querySelector('${group("unassigned")}');const control=g.querySelector('.shelf-group-control');if(control.getAttribute('aria-expanded')==='false')control.click();return true;})()`);
    await lane.evaluate(`(() => { window.__assignCalls = []; const fetch = window.fetch.bind(window); window.fetch = (url, options) => { if (String(url).endsWith('/__daemon/rpc')) { const call = JSON.parse(options.body); if (call.method === 'todo.assign') window.__assignCalls.push(call); if (call.method === window.__failure?.method) { const failure = window.__failure; window.__failure = null; return Promise.resolve(new Response(JSON.stringify({error:{code:-32003,message:failure.message}}), {headers:{'Content-Type':'application/json'}})); } } return fetch(url, options); }; return true; })()`);
    await lane.browser("click", ".shelf-done-line button:first-child");
    await lane.until("document.querySelector('.todo-done-fold') !== null");
    await capture("board");

    await lane.evaluate(`(() => {
      window.__glides = []; window.__glideRate = 1;
      const animate = Element.prototype.animate;
      Element.prototype.animate = function(...args) {
        const animation = animate.apply(this,args);
        if (!this.matches('.todo-row')) return animation;
        animation.playbackRate = window.__glideRate;
        const item = {id:Number(this.dataset.todo), canceled:false, frames:[]};
        window.__glides.push(item);
        animation.addEventListener('cancel',()=>{item.canceled=true;});
        const sample = () => {
          const box=this.getBoundingClientRect();
          item.frames.push({t:performance.now(),x:box.left,y:box.top,active:this.getAnimations().filter(a=>a.playState==='running').length});
          if(animation.playState==='running') requestAnimationFrame(sample);
        };
        requestAnimationFrame(sample);
        return animation;
      };
      return true;
    })()`);

    const moved = made[4]!;
    const from = await point(`.shelf [data-todo="${moved.id}"] .todo-row-button`);
    const to = await point(`${group(agents[0]!.id)} .shelf-group-head`);
    await lane.browser("mouse", "move", String(from.x), String(from.y));
    await lane.browser("mouse", "down");
    await lane.browser("mouse", "move", String(from.x), String(from.y - 6));
    await lane.until("!!document.querySelector('[data-dnd-placeholder]')");
    await lane.browser("mouse", "move", String(to.x), String(to.y));
    await lane.until(`!!document.querySelector('${group(agents[0]!.id)}[data-drop-target]')`);
    expect(await lane.evaluate("window.__assignCalls.length")).toBe(0);
    expect(await app.rpc("todo.get", { id: moved.id })).toMatchObject({ id: moved.id, home: home.id, owner: null, ...saved.get(moved.id) });
    await capture("drag-preview");
    await lane.browser("press", "Escape");
    await lane.browser("mouse", "up");
    await lane.until("!document.querySelector('[data-dnd-placeholder]')");
    expect(await lane.evaluate("window.__assignCalls.length")).toBe(0);
    expect(await app.rpc("todo.get", { id: moved.id })).toMatchObject({ id: moved.id, home: home.id, owner: null, ...saved.get(moved.id) });

    await lane.browser("mouse", "move", String(from.x), String(from.y));
    await lane.browser("mouse", "down");
    await lane.browser("mouse", "move", String(from.x), String(from.y - 6));
    await lane.until("!!document.querySelector('[data-dnd-placeholder]')");
    await lane.browser("mouse", "move", String(to.x), String(to.y));
    await lane.browser("mouse", "up");
    await observe(moved.id, agents[0]!.id);
    expect(await lane.evaluate<number>(`window.__glides.filter(item=>item.id===${moved.id}).length`)).toBe(1);
    await focus(made[5]!.id);
    await lane.evaluate("window.__failure = {method:'todo.assign',message:'Agent unavailable; choose another owner'}");
    await key("3", "Digit3");
    await lane.until(`!!document.querySelector('.app-toast [role=alert]')`);
    expect(await app.rpc("todo.get", { id: made[5]!.id })).toMatchObject({ id: made[5]!.id, home: home.id, owner: me, ...saved.get(made[5]!.id) });
    await capture("assign-failure");
    await key("3", "Digit3");
    await observe(made[5]!.id, agents[2]!.id);
    await focus(made[6]!.id);
    await lane.browser("press", "o");
    await lane.until("!!document.querySelector('[role=menu]')");
    await lane.browser("press", "ArrowDown");
    await lane.browser("press", "Enter");
    await observe(made[6]!.id, agents[0]!.id);

    await lane.browser("focus", '[role="switch"]');
    await lane.evaluate("window.__kept = document.activeElement; window.__scroll = [...document.querySelectorAll('.rail, .shelf-body')].map(el => el.scrollTop)");
    await lane.browser("press", "Space");
    await lane.until("document.querySelector('[role=switch]').getAttribute('aria-checked')==='true'");
    await observe(made[7]!.id, agents[0]!.id);
    expect(await lane.evaluate("document.activeElement === window.__kept")).toBe(true);
    await lane.evaluate("window.__scrollAfterAuto = [...document.querySelectorAll('.rail, .shelf-body')].map(el => el.scrollTop)");
    const prompts = await readFile(join(scratch, "prompts.jsonl"), "utf8");
    expect(prompts).toContain(`Todo #${made[7]!.id}`);
    await capture("auto-hand-off");

    const beforeBurst = await lane.evaluate<number>(`window.__glides.filter(item=>item.id===${moved.id}).length`);

    await lane.evaluate("window.__glideRate = 0");
    await app.rpc("todo.assign", { id: moved.id, owner: actor(agents[1]!.id) });
    await lane.until(`window.__glides.filter(item=>item.id===${moved.id}).length===${beforeBurst + 1}`);
    await app.rpc("todo.assign", { id: moved.id, owner: actor(agents[2]!.id) });
    await observe(moved.id, agents[2]!.id);
    await lane.until(`window.__glides.filter(item=>item.id===${moved.id}).length===${beforeBurst + 2} && window.__glides.filter(item=>item.id===${moved.id})[${beforeBurst}].canceled`);
    expect(await lane.evaluate<boolean>("window.__glides.every(item=>item.frames.every(frame=>frame.active<=1))")).toBe(true);
    await lane.evaluate("(() => { window.__glideRate = 1; for (const row of document.querySelector('.shelf').querySelectorAll('.todo-row')) for (const animation of row.getAnimations()) animation.playbackRate = 1; })()");
    // Motion frames above record the retarget; the layout Checks read its settled destination.
    await lane.evaluate("Promise.all([...document.querySelector('.shelf').querySelectorAll('.todo-row')].flatMap(row=>row.getAnimations()).map(animation=>animation.finished.catch(()=>{}))).then(()=>true)");
    await capture("burst-hand-off");
    await lane.browser("set", "media", "dark", "reduced-motion");
    const beforeReduced = await lane.evaluate<number>(`window.__glides.filter(item=>item.id===${moved.id}).length`);
    await app.rpc("todo.assign", { id: moved.id, owner: actor(agents[0]!.id) });
    await observe(moved.id, agents[0]!.id);
    expect(await lane.evaluate(`window.__glides.filter(item=>item.id===${moved.id}).length`)).toBe(beforeReduced);
    await capture("reduced-motion");
    const captures = captureDir("U3311");

    if (captures) {
      await mkdir(captures, { recursive: true });
      await writeFile(join(captures,"hand-offs-frames.json"), JSON.stringify(await lane.evaluate("window.__glides")) + "\n");
    }

    await focus(moved.id);
    await lane.browser("press", "Enter");
    await lane.until("!!document.querySelector('.todo-detail-title .todo-editable')");
    await lane.browser("dblclick", ".todo-detail-title .todo-editable p");
    await lane.until(titleEditing);
    await lane.browser("fill", "textarea[aria-label=Title]", "Release notes revised");
    await lane.evaluate("window.__failure = {method:'todo.update',message:'Save unavailable; retry your retained edit'}");
    await lane.browser("press", "Enter");
    await lane.until("document.querySelector('.app-toast [role=alert]')?.textContent.includes('Save unavailable')");
    expect(await app.rpc("todo.get", { id: moved.id })).toMatchObject({ id: moved.id, home: home.id, owner: actor(agents[0]!.id), ...saved.get(moved.id) });
    await capture("save-failure");
    await lane.until(titleEditing);
    await lane.browser("press", "Enter");
    await lane.until(`!${titleEditing}`);
    await lane.until("document.querySelector('.todo-detail-title .todo-editable p')?.textContent === 'Release notes revised' && document.activeElement !== document.body");
    saved.set(moved.id, { title: "Release notes revised", body: "" });
    await observe(moved.id, agents[0]!.id);
    await lane.browser("click", ".todo-add-notes");
    await lane.until("!!document.querySelector('.todo-detail-body .ProseMirror[aria-label=Body]')");
    await lane.browser("fill", ".todo-detail-body .ProseMirror[aria-label=Body]", "Exact body é 🧪 次の行"); // taste-skill-ignore: Unicode draft probe, not interface decoration.
    await expect.poll(async () => (await app.rpc("todo.get", { id: moved.id })).body).toBe("Exact body é 🧪 次の行"); // taste-skill-ignore: Exact Unicode round-trip assertion.
    await lane.until("document.activeElement !== document.body && !!document.querySelector('.todo-detail-body .ProseMirror')");
    saved.set(moved.id, { title: "Release notes revised", body: "Exact body é 🧪 次の行" }); // taste-skill-ignore: Expected Unicode draft value.
    await observe(moved.id, agents[0]!.id);
    // U4698e: user comments join the persisted resulting work in its Activity.
    await lane.until("!!document.querySelector('.todo-comments .todo-history-line')");
    await openHistory(lane, ".todo-comments[aria-label=Activity] .todo-history-line");
    await lane.until("!!document.querySelector('.todo-comments[aria-label=Activity] [data-change]')");
    await lane.browser("fill", ".todo-comment-field", "Reviewed release notes é 雪");
    await lane.browser("press", "Enter");
    await expect.poll(async () => (await app.rpc("todo.comments", { id: moved.id })).map(comment => comment.body)).toContain("Reviewed release notes é 雪");
    await capture("drawer-activity");

    await lane.browser("reload");
    await lane.until("!!document.querySelector('[role=switch][aria-checked=true]')");
    await lane.browser("focus", "#shelf-tab-todos");

    for (const [id, to] of expected) await observe(id, to);
    expect((await app.rpc("todo.get", { id: made[0]!.id })).owner).toEqual(me);
    expect((await app.rpc("todo.comments", { id: moved.id })).map(comment => ({ body: comment.body, author: comment.author.kind }))).toContainEqual({ body: "Reviewed release notes é 雪", author: "user" });
    await capture("project-reopened");
    await lane.browser("focus", `.rail-row[data-id="${agents[3]!.id}"]`);
    await lane.browser("press", "Enter");
    await lane.until(`!!document.querySelector('.rail-row[data-id="${agents[3]!.id}"][data-selected]')`);
    await capture("empty-agent");
    expect(lostFocus).toEqual([]);
  } catch (error) {
    console.error(error);
    console.error(await lane.evaluate("document.body.innerText"));
    console.error(await app.rpc("message.list", { to: null, status: null }));
    console.error(await readFile(target + ".log", "utf8").catch(() => "no child log"));
    console.error(await readFile(join(scratch, "prompts.jsonl"), "utf8").catch(() => "no prompts"));
    throw error;
  } finally {
    try {
      if (captureDir("U3311")) await lane.browser("record", "stop");
    } finally {
      await lane.close();
      await real.stop();
      await rm(scratch, { recursive: true, force: true });
    }
  }
}, 180_000);

// The vendor makes the work through the public CLI; the browser edits and reopens the same persisted objects.
it("u4698e_reopen_result_from_workstream", { retry: 0, timeout: 180_000 }, async () => {
  const scratch = await mkdtemp(join(tmpdir(), "u4698e-"));
  const report = join(scratch, "made.json");

  const make = `import json,subprocess,sys
rup=sys.argv[1]
def call(*args):
 p=subprocess.run([rup,*args,'--json'],capture_output=True,text=True,timeout=10)
 assert p.returncode==0,p.stderr
 return json.loads(p.stdout)
todo=call('todo','create','Release result','--body','Vendor result')
pad=call('pad','create','Release notes','--text','Vendor notes')
print(json.dumps({'todo':todo,'pad':pad}))
`;

  const real = await startRealDaemon({ FAKE_CLAUDE_RUN: JSON.stringify([["python3", "-c", make, resolve("../../target/debug/rup")]]), FAKE_CLAUDE_RUN_REPORT: report }, true);
  const lane = await openLane(1512, "dark", "u4698e-persisted", false, null);
  const app = createServedApp(real.base);

  try {
    const home = await app.rpc("rail.createWorkstream", { name: "Release", parent: null, order: { kind: "work", ask: "Prepare the release", limits: [] } });
    await app.rpc("workstream.setAuto", { id: home.id, auto: false }); // A7718: these assert the Door's own turns
    await app.rpc("rail.startDoor", { id: home.id });
    await expect.poll(async () => (await app.rpc("todo.list", null)).length, { timeout: 20_000 }).toBe(1);
    await expect.poll(async () => (await app.rpc("pad.list", null)).length, { timeout: 20_000 }).toBe(1);
    await expect.poll(() => readFile(report, "utf8").catch(() => ""), { timeout: 20_000 }).not.toBe("");
    const made = JSON.parse(await readFile(report, "utf8"));
    expect(made[0].code).toBe(0);
    const result = JSON.parse(made[0].stdout);
    const todo = result.todo;
    const pad = result.pad;
    await app.rpc("todo.move", { id: todo.id, home: home.id });
    await app.rpc("pad.move", { name: pad.name, home: home.id });
    const url = `${real.base}/harness.html?view=workstreams&items=1&daemon=1&seed=first-run`;
    await lane.browser("open", url);
    await lane.until("!!document.querySelector('[aria-label=Centre] .empty-state button')");
    await lane.browser("click", "[aria-label=Centre] .empty-state button");
    await lane.until(`!!document.querySelector('.rail-row[data-id="${home.id}"]')`);

    const selectHome = async () => {
      await lane.browser("focus", `.rail-row[data-id="${home.id}"]`);
      await lane.browser("press", "Enter");
      await lane.until(`!!document.querySelector('.rail-row[data-id="${home.id}"][data-selected]')`);
    };

    const openTodo = async () => {
      await lane.evaluate("(() => {const tab=document.querySelector('#shelf-tab-todos');if(tab.getAttribute('aria-expanded')!=='true')tab.click();return true;})()");
      await lane.until(`(() => {document.querySelector('.shelf').querySelectorAll('[data-shelf-group] .shelf-group-control[aria-expanded=false]').forEach(control => control.click()); return !!document.querySelector('[data-todo="${todo.id}"] .todo-row-button');})()`);
      await lane.browser("focus", `[data-todo="${todo.id}"] .todo-row-button`);
      await lane.browser("press", "Enter");
      await lane.until("!!document.querySelector('.todo-comment-field')");
    };

    const openPad = async () => {
      await lane.browser("click", "#shelf-tab-pads");
      await lane.until("(() => {document.querySelector('.shelf').querySelectorAll('[data-shelf-group] .shelf-group-control[aria-expanded=false], .pads-count-line[aria-expanded=false]').forEach(control => control.click());return !!document.querySelector('.pad-name');})()");
      await lane.browser("focus", ".pad-name");
      await lane.browser("press", "Enter");
      await editWalk(lane.browser);
    };

    await selectHome();
    await openTodo();
    await lane.until("!!document.querySelector('.todo-comments .todo-history-line')");
    await openHistory(lane, ".todo-comments .todo-history-line");
    await lane.until("!!document.querySelector('[data-change]')");
    await lane.browser("dblclick", ".todo-detail-title .todo-editable p");
    await lane.browser("fill", '.todo-detail-title textarea', "Reviewed release result");
    await lane.browser("press", "Enter");
    await expect.poll(async () => (await app.rpc("todo.get", { id: todo.id })).title).toBe("Reviewed release result");
    await lane.browser("fill", ".todo-comment-field", "Reviewed 日本語\nReady to publish");
    await lane.browser("press", "Enter");
    await expect.poll(async () => (await app.rpc("todo.comments", { id: todo.id })).length).toBe(1);
    await lane.browser("click", ".drawer .close");
    await lane.until("!document.querySelector('.drawer[data-mounted=true]')");
    await openPad();
    await lane.browser("focus", ".drawer .ProseMirror");
    await lane.browser("press", process.platform === "darwin" ? "Meta+a" : "Control+a");
    await lane.until("window.getSelection()?.toString() === document.querySelector('.drawer .ProseMirror')?.textContent");
    await lane.browser("type", ".drawer .ProseMirror", "Reviewed release notes");
    await expect.poll(async () => (await app.rpc("pad.read", { name: pad.name })).text).toBe("Reviewed release notes");
    await lane.browser("click", ".drawer .close");
    await lane.until("!document.querySelector('.drawer[data-mounted=true]')");
    // The served harness refuses native Project close; unloading ends this App connection.
    await lane.browser("open", "about:blank");
    await lane.browser("open", url);
    await lane.until("document.querySelectorAll('.project-tab').length === 0 && !!document.querySelector('[aria-label=Centre] .empty-state button')");
    await lane.browser("click", "[aria-label=Centre] .empty-state button");
    await lane.until(`!!document.querySelector('.rail-row[data-id="${home.id}"]')`);
    await selectHome();
    await openTodo();
    await lane.until("document.querySelector('.todo-detail-title')?.textContent.includes('Reviewed release result') && document.querySelector('.todo-comments')?.textContent.includes('Ready to publish')");
    await lane.capture("U4698e", "persisted-todo");
    expect(await app.rpc("todo.get", { id: todo.id })).toMatchObject({ id: todo.id, home: home.id, title: "Reviewed release result", body: "Vendor result", creator: todo.creator });
    expect(await app.rpc("todo.comments", { id: todo.id })).toMatchObject([{ body: "Reviewed 日本語\nReady to publish", author: { kind: "user", id: "you" } }]);
    await lane.browser("click", ".drawer .close");
    await lane.until("!document.querySelector('.drawer[data-mounted=true]')");
    await openPad();
    await lane.until("document.querySelector('.drawer .ProseMirror')?.textContent.includes('Reviewed release notes')");
    await lane.capture("U4698e", "persisted-pad");
    expect(await app.rpc("pad.read", { name: pad.name })).toMatchObject({ incarnation: pad.incarnation, name: pad.name, home: home.id, text: "Reviewed release notes" });
  } catch (error) {
    throw new Error(JSON.stringify({ cause: String(error), screen: await lane.evaluate("document.body.innerText"), todos: await app.rpc("todo.list", null) }));
  } finally {
    await lane.close();
    await real.stop();
    await rm(scratch, { recursive: true, force: true });
  }
});
