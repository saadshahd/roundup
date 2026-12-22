import { plainFailure } from "../app/refusalCopy";
import { createEffect, createSignal, createMemo, For, Loading, onCleanup, refresh, Show, untrack } from "solid-js";
import { logFailureAs } from "../app/log";
import type { JSX } from "@solidjs/web";
import type { App, AppSettingsPage } from "../app/seam";
import { useUpdates } from "../state/updates";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { Icon } from "../ink/Icon";
import { IconButton } from "../ui/IconButton";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { registerKeys } from "../keys/registry";
import { Combobox } from "../ui/Combobox";
import { Tabs } from "../ui/Tabs";
import { Field } from "../ui/Field";
import { Deferred } from "../ui/Deferred";
import { Switch } from "../ui/Switch";
import { Select } from "../ui/Select";
import * as v from "valibot";
import { draftStorage } from "../state/storage";
import { createSettingsView, type SettingsViewState } from "../state/settingsView";
import { setByFile } from "./configFile";
import { appSettings, saveAppSettings, terminalRanges, terminalType } from "./preferences";
import { clearLegacyGpuTerminalFlag } from "../terminal/lazyEmulator";
import { AlertSettings } from "./AlertSettings";
import { chooseIconNames } from "../ui/Tip";
import { ResetWarnings } from "./ResetWarnings";
import { lazyOnIdle } from "../app/idleChunks";
import { settingsEntries } from "./entries";
import { markControls } from "./place";
import { EarlierVersions } from "./EarlierVersions";
import { LookForUpdates, UpdateRow, updateFailure } from "./UpdateRow";
import { SettingsGroup, SettingsResults, SettingsShell } from "./SettingsShell";
import { type ConnectedProject } from "../state/connectedProject";
import { ProjectContent, ProjectTab } from "./ProjectPage";
import { EnginesSettings } from "./EnginesSettings";
import { createSettingsSearch } from "./search";
import { createViewedProject } from "./viewedProject";
import { ExtensionContents, ExtensionTabs } from "./ExtensionPage";
import { createExtensionRows } from "./AllExtensions";

const MachinesSettings = lazyOnIdle("settings.machines", () => import("./MachinesSettings").then(module => module.MachinesSettings));

const PhoneSettings = lazyOnIdle("settings.phone", () => import("./PhoneSettings").then(module => module.PhoneSettings));

const SharingSettings = lazyOnIdle("settings.sharing", () => import("./SharingSettings").then(module => module.SharingSettings));

/** The segment control loads with the first page that shows one, not with the App. */
const SegmentGroup = <V extends string>(props: Parameters<typeof import("../ui/SegmentGroup").SegmentGroup<V>>[0]) =>
  <Deferred load={() => import("../ui/SegmentGroup")} label={props.label}>{module => <module.SegmentGroup {...props} />}</Deferred>;

/** U7650a: Hide, Show once or Always show for the tooltips that only name an icon. */
const IconNames = (props: { onFailure: (failure: string | null) => void }) => (
  <SegmentGroup label={copy.iconNamesLabel} segments={[{ value: "hide", label: copy.iconNamesHide }, { value: "once", label: copy.iconNamesOnce }, { value: "always", label: copy.iconNamesAlways }]} value={appSettings().iconNames} onValueChange={choice => { if (choice === "hide" || choice === "once" || choice === "always") void chooseIconNames(choice).then(props.onFailure); }} />
);

const NeedsProject = (props: { project: string | null; children: (project: () => string) => JSX.Element }) => (
  <Show when={props.project} fallback={<p class="settings-hint settings-machines-note">{copy.openProjectFirst}</p>}>{project => props.children(project)}</Show>
);

const GpuTerminalSwitch = (props: { onSave: (gpuTerminal: boolean) => void }) => (
  <Switch description={copy.gpuTerminalHint} showDescription checked={appSettings().gpuTerminal} onCheckedChange={gpuTerminal => { if (!gpuTerminal) clearLegacyGpuTerminalFlag(); props.onSave(gpuTerminal); }}>{copy.gpuTerminal}</Switch>
);

const closeOnOutsideChange = (props: { project: () => string | null; navigation?: () => string; onOpenChange?: (open: boolean) => void }, view: SettingsViewState, reset: () => void) => {
  let lastProject = untrack(props.project);

  createEffect(() => [props.project(), props.navigation?.()] as const, ([current]) => {
    reset();

    const switched = current !== lastProject;

    lastProject = current;

    if (!switched && view.open()) { props.onOpenChange?.(false); view.close(false); }
  }, { defer: true });
};

/** One App-wide center view, available even before a Project is open. */
export const AppSettings = (props: { app: App; project: () => string | null; connectionOf?: (path: string) => ConnectedProject | undefined; onOpenChange?: (open: boolean) => void; view?: SettingsViewState; navigation?: () => string }) => {
  const view = props.view ?? createSettingsView();
  const updates = useUpdates();
  const [section, setSection] = createSignal<string>(copy.settingsAgents);
  const [failure, setFailure] = createSignal<string | null>(null);
  const { viewed, connection: viewedConnection, setNamed } = createViewedProject(props, () => { if (section() === copy.settingsProjectPage) setSection(copy.settingsAgents); });
  const extensions = createExtensionRows(() => view.open() ? viewedConnection() : undefined); const [numericFailure, setNumericFailure] = createSignal<Record<string, string | null>>({});
  const drafts = draftStorage("app-settings");
  const offeredLine = dismissable(() => offered()?.failure);
  const conflictLine = dismissable(() => numericFields.some(({ name }) => conflicted(name)) ? copy.settingsConflict : null);
  const draftLine = dismissable(() => drafts.problem() ? copy.draftRetention(copy.settings, copy.settingsTerminal, drafts.problem()!.cause) : null);
  drafts.validate("settings", v.object({ text: v.string(), saved: v.optional(v.string()) }));
  const destination = (field: string) => ({ surface: "settings", object: field, recipient: null });
  const current = (field: string) => drafts.list().findLast(draft => draft.destination.surface === "settings" && draft.destination.object === field);

  type Numeric = keyof typeof terminalRanges;

  const field = (name: "fontFamily" | Numeric) => String(current(name)?.value.text ?? appSettings()[name]);

  const edit = (name: "fontFamily" | Numeric, input: HTMLInputElement) => drafts.edit(destination(name), { text: input.value, saved: current(name)?.value.saved ?? String(appSettings()[name]) },
    { start: input.selectionStart ?? 0, end: input.selectionEnd ?? 0, direction: input.selectionDirection ?? "none" }, "ordinary");

  const ownSaves = new Map<string, { from: string; to: string }>();

  const conflicted = (name: "fontFamily" | Numeric) => {
    const saved = String(appSettings()[name]);
    const baseline = current(name)?.value.saved;
    const own = ownSaves.get(name);

    return baseline !== undefined && baseline !== saved && !(own?.from === baseline && own.to === saved);
  };

  const commit = async (name: "fontFamily" | Numeric, value: string | number) => {
    const draft = current(name);
    const revision = draft?.revision;

    if (conflicted(name)) return;

    ownSaves.set(name, { from: String(draft?.value.saved ?? appSettings()[name]), to: String(value) });

    if (revision) await drafts.submit(revision);
    const cause = await saveAppSettings({ [name]: value });
    setFailure(cause);

    if (cause !== null) ownSaves.delete(name);

    if (revision) await drafts.settle(revision, cause === null ? "acknowledged" : "failed");
    const newer = current(name);

    if (cause === null && newer?.status === "draft" && newer.revision !== revision && newer.value.saved === draft?.value.saved)
      drafts.edit(destination(name), { ...newer.value, saved: String(value) }, newer.selection, "ordinary", newer.revision);
  };

  // U5242c: what Back closed, until another view opens; Forward reopens it as `⌘,` does.
  const [forward, setForward] = createSignal(false);

  const close = () => { props.onOpenChange?.(false); view.close(); };

  const back = () => { setForward(true); close(); };

  closeOnOutsideChange(props, view, () => setForward(false));

  /** U7208f: a named page shows whether Settings is closed, open on another page or showing a search. */
  const show = (page?: AppSettingsPage | null) => {
    if (page === "updates") { setQuery(""); setSection(copy.settingsUpdates); }

    setForward(false);

    if (view.open()) return;

    view.show(document.activeElement instanceof HTMLElement ? document.activeElement : document.body);
    props.onOpenChange?.(true);
  };

  onCleanup(untrack(() => props.app.onAppSettings(show)));
  onCleanup(untrack(() => updates.onShow(show)));
  onCleanup(untrack(() => props.app.onProjectPage(({ path }) => {
    setForward(false);

    if (path !== props.project() || !view.open()) return;
    props.onOpenChange?.(false);
    view.close();
  })));
  registerKeys({ kind: "app" }, [
    { chords: ["Meta+Comma"], run: () => show() },
    { chords: ["Meta+BracketLeft"], when: () => view.open(), run: event => { event.preventDefault(); back(); } },
    { chords: ["Meta+BracketRight"], when: () => forward() && !view.open(), run: event => { event.preventDefault(); show(); } },
  ]);

  const listModels = async (path: string) => {
    try {
      return { list: await props.app.forProject(path).rpc("models.list", null), failure: null };
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      return { list: null, failure: plainFailure(error) };
    }
  };

  // Closed, the last answer stays; each opening of the view asks again.
  const offered = createMemo<Awaited<ReturnType<typeof listModels>> | undefined>(previous => {
    const path = view.open() && props.project();

    return path ? listModels(path) : previous;
  }, { loadingValue: undefined });

  const editors = createMemo<Awaited<ReturnType<typeof props.app.listEditors>> | undefined>(previous => view.open() ? props.app.listEditors().catch(logFailureAs("listEditors", [])) : previous, { loadingValue: undefined });

  const save = async (patch: Parameters<typeof saveAppSettings>[0]) => setFailure(await saveAppSettings(patch));

  const numericFields = [
    { name: "fontSize", label: copy.fontSize, hint: copy.fontSizeHint },
    { name: "lineHeight", label: copy.lineHeight, hint: copy.lineHeightHint },
    { name: "letterSpacing", label: copy.letterSpacing, hint: copy.letterSpacingHint },
  ] as const;

  const validNumber = (name: Numeric) => {
    const text = field(name);
    const value = Number(text);
    const range = terminalRanges[name];

    return text.trim() !== "" && Number.isFinite(value) && value >= range.min && value <= range.max ? value : null;
  };

  const [selectedType, setSelectedType] = createSignal<{ fontFamily?: string; fontWeight?: number }>({});

  const chooseType = async (patch: { fontFamily?: string; fontWeight?: number }) => {
    setSelectedType(previous => ({ ...previous, ...patch }));
    const failure = await saveAppSettings(patch);
    setFailure(failure);
    setSelectedType(previous => {
      const remaining = { ...previous };

      if (patch.fontFamily === remaining.fontFamily) delete remaining.fontFamily;

      if (patch.fontWeight === remaining.fontWeight) delete remaining.fontWeight;

      return remaining;
    });
  };

  const preview = createMemo((previous: ReturnType<typeof terminalType> | undefined) => {
    const type = terminalType({ ...appSettings(), ...selectedType() });

    for (const { name } of numericFields) type[name] = validNumber(name) ?? previous?.[name] ?? type[name];

    return type;
  });

  const commitNumber = (name: Numeric, label: string) => {
    const value = validNumber(name);
    const { min, max } = terminalRanges[name];
    setNumericFailure(previous => ({ ...previous, [name]: value === null ? (name === "fontSize" ? copy.fontSizeRefusal(min, max) : copy.numericRefusal(label, min, max)) : null }));

    if (value !== null && (current(name) || value !== appSettings()[name])) void commit(name, value);
  };

  const chooseEngine = (engine: string) => {
    const list = offered()?.list;
    const patch: Parameters<typeof saveAppSettings>[0] = { engine, engineLabel: list?.engines.find(item => item.id === engine)?.label ?? "" };

    if (appSettings().engine !== engine) { patch.model = ""; patch.modelLabel = ""; }

    save(patch);
  };

  const defaults = [{ value: "", label: copy.modelDefault }];

  // U5242d: the draft value is the one clicked until its save settles; the real App changes only when it commits.
  const [pendingAppearance, setPendingAppearance] = createSignal<{ mode?: ReturnType<typeof appSettings>["mode"]; interfaceScale?: ReturnType<typeof appSettings>["interfaceScale"] }>({});

  const chooseAppearance = async (patch: ReturnType<typeof pendingAppearance>) => {
    setPendingAppearance(previous => ({ ...previous, ...patch }));
    await save(patch);
    setPendingAppearance(previous => {
      const remaining = { ...previous };

      if (patch.mode === remaining.mode) delete remaining.mode;

      if (patch.interfaceScale === remaining.interfaceScale) delete remaining.interfaceScale;

      return remaining;
    });
  };

  const previewMode = () => {
    const mode = pendingAppearance().mode ?? appSettings().mode;

    return mode === "system" ? (globalThis.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light") : mode;
  };

  const previewScale = () => pendingAppearance().interfaceScale ?? appSettings().interfaceScale;

  const numericControl = (name: Numeric, label: string, hint: string) => <>
        <Field.Root class="settings-field" disabled={setByFile(name)} invalid={!!numericFailure()[name]}>
          <Field.Label>{label}</Field.Label>
          <Field.Input type="number" aria-label={label} {...terminalRanges[name]} defaultValue={field(name)}
            onInput={event => edit(name, event.currentTarget)} onBlur={() => commitNumber(name, label)}
            onKeyDown={event => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); commitNumber(name, label); } }} />
          <Show when={setByFile(name) ? copy.setByFile("look.json") : hint}>{text => <Field.HelperText>{text()}</Field.HelperText>}</Show>
        </Field.Root>
  </>;

  // Each setting has one control; a page or a search result mounts it, never both (U5243b).
  const fontSizeControl = () => numericControl("fontSize", copy.fontSize, copy.fontSizeHint);
  const lineHeightControl = () => numericControl("lineHeight", copy.lineHeight, copy.lineHeightHint);
  const letterSpacingControl = () => numericControl("letterSpacing", copy.letterSpacing, copy.letterSpacingHint);

  const controls = markControls({
    permission: () => (
        <Select description={copy.permissionHint} label={copy.permissionMode} value={appSettings().permissionMode} choices={[
          { value: "", label: copy.permissionDefault }, { value: "default", label: copy.permissionAsk },
          { value: "acceptEdits", label: copy.permissionEdits }, { value: "plan", label: copy.permissionPlan }, { value: "auto", label: copy.permissionAuto },
        ]} onValueChange={permissionMode => { if (permissionMode === "" || permissionMode === "default" || permissionMode === "acceptEdits" || permissionMode === "plan" || permissionMode === "auto") save({ permissionMode }); }} />
    ),
    engine: () => (
          <Field.Root class="settings-field"><Field.Label>{copy.engine}</Field.Label><Combobox.Picker label={copy.engine} value={appSettings().engine} savedLabel={appSettings().engineLabel || copy.editorAutomatic}
            items={[{ value: "", label: copy.editorAutomatic }, ...(offered()?.list?.engines ?? []).filter(item => item.id !== "auto").map(item => ({ value: item.id, label: item.label }))]}
            onSelect={chooseEngine} /><Field.HelperText>{copy.engineHint}</Field.HelperText></Field.Root>
    ),
    model: () => (
          <Show when={appSettings().engine !== ""}><Field.Root class="settings-field"><Field.Label>{copy.model}</Field.Label><Combobox.Picker label={copy.model} value={appSettings().model} savedLabel={appSettings().modelLabel || copy.model}
            items={[...defaults, ...((offered()?.list?.engines.find(item => item.id === appSettings().engine) ?? offered()?.list?.engines[0])?.models ?? []).map(item => ({ value: item.id, label: item.label }))]}
            onSelect={model => save({ model, modelLabel: (offered()?.list?.engines.find(item => item.id === appSettings().engine) ?? offered()?.list?.engines[0])?.models.find(item => item.id === model)?.label ?? "" })} /><Field.HelperText>{copy.modelHint}</Field.HelperText></Field.Root></Show>
    ),
    engines: () => <NeedsProject project={props.project()}>{project => <EnginesSettings app={props.app} project={project()} />}</NeedsProject>, naming: () => <Deferred load={() => import("./NamingSettings")} label={copy.automaticRenaming}>{module => <module.NamingSettings app={props.app} />}</Deferred>,
    reports: () => <Deferred load={() => import("./ReportingSettings")} label={copy.automaticReports}>{module => <module.ReportingSettings app={props.app} />}</Deferred>,
    codeEditor: () => {
      const saved = appSettings().codeEditor, installed = editors() ?? [];

      return <Select label={copy.codeEditor} description={copy.codeEditorHint} value={saved}
        choices={[{ value: "", label: copy.editorAutomatic }, ...installed.map(({ id, name }) => ({ value: id, label: name })), ...saved && !installed.some(({ id }) => id === saved) ? [{ value: saved, label: saved }] : []]}
        onValueChange={codeEditor => void save({ codeEditor })} />;
    },
    linksHeader: () => <Switch description={copy.linksHeaderHint} showDescription checked={appSettings().linksHeader} onCheckedChange={linksHeader => save({ linksHeader })}>{copy.linksHeader}</Switch>, gpuTerminal: () => <GpuTerminalSwitch onSave={gpuTerminal => void save({ gpuTerminal })} />,
    fontFamily: () => <>
        <Select label={copy.fontFamily} description={setByFile("fontFamily") ? copy.setByFile("look.json") : copy.fontFamilyHint} disabled={setByFile("fontFamily")} value={appSettings().fontFamily}
          choices={[{ value: "", label: copy.fontDefault }, ...[...new Set(["Fira Code", "Menlo", "Monaco", "monospace", appSettings().fontFamily].filter(Boolean))].map(value => ({ value, label: value }))]}
          onValueChange={value => chooseType({ fontFamily: value })} />
        <Show when={current("fontFamily")}>{draft => <Field.Root class="settings-field"><Field.Label>{copy.fontFamily}</Field.Label><Field.Input aria-label={copy.fontFamily} defaultValue={String(draft().value.text)} spellcheck="false" autocorrect="off" autocapitalize="off"
          onInput={event => edit("fontFamily", event.currentTarget)}
          onKeyDown={event => { if (event.key === "Enter" && !event.isComposing) void commit("fontFamily", field("fontFamily")); }} /></Field.Root>}</Show>
    </>,
    fontWeight: () => (
        <SegmentGroup label={copy.fontWeight} value={String(appSettings().fontWeight)} description={copy.fontWeightHint} segments={[300, 400, 500, 600].map(value => ({ value: String(value), label: String(value) }))}
          onValueChange={value => { const weight = Number(value);

 if (weight === 300 || weight === 400 || weight === 500 || weight === 600) void chooseType({ fontWeight: weight }); }} />
    ),
    padWidth: () => <SegmentGroup label={copy.defaultWidth} description={copy.defaultWidthHint} segments={copy.padWidths} value={appSettings().padWidth} onValueChange={padWidth => void save({ padWidth })} />,
    quickAdd: () => <Deferred load={() => import("./ShortcutSetting")} label={copy.quickAddTodo}>{module => <module.ShortcutSetting field="quickAdd" capture={props.app.capture} onFailure={setFailure} />}</Deferred>,
    quickAddAnywhere: () => <Deferred load={() => import("./ShortcutSetting")} label={copy.quickAddAnywhere}>{module => <module.ShortcutSetting field="quickAddAnywhere" capture={props.app.capture} onFailure={setFailure} />}</Deferred>,
    mode: () => (
        <SegmentGroup description={setByFile("mode") ? copy.setByFile("look.json") : copy.modeHint} disabled={setByFile("mode")} label={copy.settingsAppearance} segments={[{ value: "dark", label: copy.modeDark }, { value: "light", label: copy.modeLight }, { value: "system", label: copy.modeSystem }]} value={appSettings().mode}
          onValueChange={mode => void chooseAppearance({ mode })} />
    ),
    interfaceScale: () => (
        <SegmentGroup label={copy.interfaceScale} description={setByFile("interfaceScale") ? copy.setByFile("look.json") : copy.interfaceScaleHint} disabled={setByFile("interfaceScale")} value={appSettings().interfaceScale} segments={[
          { value: "small", label: copy.interfaceSmall, content: <span class="settings-scale-small">{copy.interfaceSample}</span> },
          { value: "default", label: copy.settingsDefault, content: <span class="settings-scale-default">{copy.interfaceSample}</span> },
          { value: "large", label: copy.interfaceLarge, content: <span class="settings-scale-large">{copy.interfaceSample}</span> },
        ]} onValueChange={interfaceScale => void chooseAppearance({ interfaceScale })} />
    ),
    fontSize: fontSizeControl,
    lineHeight: lineHeightControl,
    letterSpacing: letterSpacingControl,
    lookForUpdates: () => <LookForUpdates updates={updates} onChange={lookForUpdates => save({ lookForUpdates })} />,
    updateRoundup: () => <UpdateRow program="roundup" updates={updates} />, updateCore: () => <UpdateRow program="core" updates={updates} />,
    focusMarkers: () => (
        <Switch description={copy.focusMarkersHint} checked={appSettings().focusMarkers} onCheckedChange={focusMarkers => save({ focusMarkers })}>{copy.focusMarkers}</Switch>
    ),
  });

  // U7314e: every failure of this screen is a Toast, whichever page or search result holds its field.
  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });
  createMessageToast({ started: true, get message() { return offeredLine.message(); }, dismiss: offeredLine.dismiss, recover: { run: () => refresh(offered), label: copy.storageRetry } });
  createMessageToast({ started: true, get message() { return draftLine.message(); }, dismiss: draftLine.dismiss, recover: { run: () => drafts.retry(), label: copy.storageRetry } });
  createMessageToast({ started: true, get message() { return conflictLine.message(); }, dismiss: conflictLine.dismiss, action: <For each={numericFields.filter(({ name }) => conflicted(name))}>{({ name, label }) => <BusyButton kind="quiet" busyLabel={copy.discarding} onClick={() => { const draft = current(name);

 return draft ? drafts.discard(draft.revision) : undefined; }}>{copy.discardSettingsEdit(label)}</BusyButton>}</For> });

  for (const { name } of numericFields) createMessageToast({ started: true, get message() { return numericFailure()[name]; }, dismiss: () => setNumericFailure(previous => ({ ...previous, [name]: null })) });

  for (const program of ["roundup", "core", "check", "earlier"] as const) createMessageToast({ started: true, get message() { return program === "check" ? (updates.checkFailed() ? copy.updateCheckFailed : null) : program === "earlier" ? (updates.earlierFailed() ? copy.earlierFailed : null) : updateFailure(updates, program); }, dismiss: () => program === "check" ? updates.dismissCheck() : program === "earlier" ? updates.dismissEarlier() : updates.dismiss(program) });

  const projectName = () => viewedConnection()?.project?.name ?? viewed()?.split("/").findLast(Boolean) ?? "";

  const entries = (path: string | null = viewed()) => settingsEntries({ viewed: () => path, updates, numericFields });
  const { query, setQuery, searching, results } = createSettingsSearch(entries, { setProject: setNamed, setSection, show: () => show() });

  return <>
    <Show when={view.open()}>
    <SettingsShell heading={copy.settings} hideHeading onClose={back}>
      <Tabs.Root lazyMount value={section()} onValueChange={({ value }) => setSection(value)} activationMode="automatic" orientation="vertical" class="settings-sections">
        <aside class="settings-navigation">
        <div class="settings-history">
          <IconButton class="settings-back" aria-label={copy.settingsBack} onClick={back}><Icon name="arrow-left" /></IconButton>
          <IconButton class="settings-forward-disabled" aria-label={copy.settingsForward} disabled><Icon name="arrow-right" /></IconButton>
        </div>
        <h2 class="settings-title">{copy.settings}</h2>
        <Field.Root class="settings-search">
          <Field.Label class="settings-search-label">{copy.settingsSearch}</Field.Label>
          <Field.Input type="search" placeholder={copy.settingsSearch} value={query()} spellcheck="false" autocorrect="off" autocapitalize="off" autocomplete="off"
            onValueChange={setQuery}
            onKeyDown={event => {
              if (event.isComposing) return;

              if (event.key === "Escape" && query() !== "") { event.preventDefault(); setQuery(""); }

              if (event.key === "ArrowDown" && searching()) {
                event.preventDefault();
                document.querySelector<HTMLElement>(".settings-result :is(input, button, [role=combobox], [role=radio], [role=switch], textarea)")?.focus();
              }
            }} />
        </Field.Root>
        <Show when={!searching()}>
        <Tabs.List aria-label={copy.settings}>
          <div class="settings-category" aria-hidden="true">{copy.categoryAgents}</div>
          <Tabs.Trigger value="Agents">{copy.settingsAgents}</Tabs.Trigger>
          <Tabs.Trigger value="Engines">{copy.settingsEngines}</Tabs.Trigger>
          <Tabs.Trigger value="Alerts">{copy.settingsAlerts}</Tabs.Trigger>
          <ProjectTab viewed={viewed()} name={projectName()} />
          <div class="settings-category" aria-hidden="true">{copy.categoryLook}</div>
          <Tabs.Trigger value="Appearance">{copy.settingsAppearance}</Tabs.Trigger>
          <Tabs.Trigger value="Terminal">{copy.settingsTerminal}</Tabs.Trigger>
          <Tabs.Trigger value="Editor">{copy.settingsEditor}</Tabs.Trigger>
          <Tabs.Trigger value="Pads">{copy.settingsPads}</Tabs.Trigger>
          <Tabs.Trigger value="Shortcuts">{copy.settingsShortcuts}</Tabs.Trigger>
          <div class="settings-category" aria-hidden="true">{copy.categoryDevices}</div>
          <Tabs.Trigger value="Machines">{copy.settingsMachines}</Tabs.Trigger><Tabs.Trigger value="Phone">{copy.settingsPhone}</Tabs.Trigger><Tabs.Trigger value="Sharing">{copy.settingsSharing}</Tabs.Trigger>
          <ExtensionTabs entries={extensions.entries()} project={projectName()} />
          <div class="settings-category" aria-hidden="true">{copy.categoryRoundup}</div>
          <Tabs.Trigger value="Updates">{copy.settingsUpdates}</Tabs.Trigger>
        </Tabs.List>
        </Show>
        </aside>
      <div class="settings-content">
      <Show when={!searching()} fallback={<SettingsResults results={results()} controls={controls} />}>
      <Tabs.Content value="Agents"><SettingsGroup name={copy.settingsAgents}>
        {controls.permission()}
        {controls.engine()}{controls.model()}
        {controls.naming()}{controls.reports()}
      </SettingsGroup></Tabs.Content>
      <Tabs.Content value="Engines"><SettingsGroup hideHeading name={copy.settingsEngines}>{controls.engines()}</SettingsGroup></Tabs.Content>
      <Tabs.Content value={copy.settingsProjectPage}><ProjectContent connection={viewedConnection()} /></Tabs.Content>
      <Tabs.Content value="Terminal"><SettingsGroup hideHeading name={copy.settingsTerminal}>
        {controls.fontFamily()}
        {controls.fontWeight()}{controls.fontSize()}{controls.lineHeight()}{controls.letterSpacing()}
        <Deferred load={() => import("./TerminalPreview")} label={copy.terminalPreview}>{module => <module.TerminalPreview type={preview()} />}</Deferred>
        {controls.gpuTerminal()}
      </SettingsGroup>
      <SettingsGroup name={copy.aboveTerminal}>{controls.linksHeader()}</SettingsGroup></Tabs.Content>
      <Tabs.Content value="Editor"><SettingsGroup hideHeading name={copy.settingsEditor}>{controls.codeEditor()}</SettingsGroup></Tabs.Content>
      <Tabs.Content value="Shortcuts"><SettingsGroup name={copy.settingsShortcuts}><Deferred load={() => import("./ShortcutSetting")} label={copy.settingsShortcuts}>{module => <module.ShortcutSettings capture={props.app.capture} app={props.app} project={props.project} onFailure={setFailure} />}</Deferred></SettingsGroup></Tabs.Content>
      <Tabs.Content value="Appearance"><SettingsGroup name={copy.settingsAppearance}>
        {controls.mode()}
        {controls.interfaceScale()}
        <section class={`settings-appearance-preview ${previewMode()}-theme`} aria-label={copy.appearancePreview} data-mode={previewMode()} data-scale={previewScale()}>
          <div class="settings-mode-preview">{copy.appearancePreviewSample}</div>
        </section>
        {controls.focusMarkers()}<IconNames onFailure={setFailure} />
      </SettingsGroup></Tabs.Content>
      <Tabs.Content value="Machines"><Loading><MachinesSettings app={props.app} project={props.project} /></Loading></Tabs.Content><Tabs.Content value="Phone"><SettingsGroup hideHeading name={copy.settingsPhone}><Loading><NeedsProject project={props.project()}>{project => <PhoneSettings app={props.app} project={project()} connectionOf={props.connectionOf} />}</NeedsProject></Loading></SettingsGroup></Tabs.Content><Tabs.Content value="Sharing"><SettingsGroup hideHeading name={copy.settingsSharing}><Loading><NeedsProject project={props.project()}>{project => <SharingSettings app={props.app} project={project()} />}</NeedsProject></Loading></SettingsGroup></Tabs.Content>
      <Tabs.Content value="Pads"><SettingsGroup name={copy.settingsPads}>{controls.padWidth()}</SettingsGroup></Tabs.Content><ExtensionContents extensions={extensions} connection={viewedConnection()} />
      <Tabs.Content value="Updates"><SettingsGroup name={copy.settingsUpdates} action={<BusyButton kind="icon" aria-label={copy.checkForUpdates} busyLabel={copy.checkingForUpdates} busy={updates.checking()} onClick={() => updates.check()}><Icon name="rotate-cw" /></BusyButton>}>
        <Show when={updates.facts()}>{controls.lookForUpdates()}</Show>
        <Show when={updates.facts()?.roundup}>{controls.updateRoundup()}</Show>
        <Show when={updates.facts()}>{controls.updateCore()}</Show><Show when={updates.facts()?.roundup}><EarlierVersions updates={updates} /></Show>
      </SettingsGroup>
      </Tabs.Content>
      <Tabs.Content value="Alerts"><SettingsGroup name={copy.settingsAlerts}>
        <AlertSettings save={save} />
      </SettingsGroup>
      <SettingsGroup name={copy.resetWarningsLabel}><ResetWarnings onFailure={setFailure} /></SettingsGroup></Tabs.Content>
      </Show>
      </div></Tabs.Root>
    </SettingsShell>
    </Show>
  </>;
};
