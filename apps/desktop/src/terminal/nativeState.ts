import type { UnlistenFn } from "../app/tauri";
import { untrack } from "solid-js";
import { createReservedKeysFeed, type ReservedKeysFeed } from "./nativeReservedKeys";
import { copy as appCopy } from "./copy";
import { appSettings } from "../settings/preferences";
import type { EchoProbe, ScrollPlace, ScrollRange, Size, ViewRows } from "./emulator";
import { DEFAULT_FONT_SIZE } from "./fontSize";
import { terminalTokens } from "./fonts";
import type { LinkProbe } from "./linkGestures";
import type { Printed } from "./links";
import type { PlayLine } from "./playLines";
import type { TurnRows } from "./turns";
import { allocateSurfaceId, callNativeNow, createNativeCaller, type FontConfig, type NativeCaller, type RectState, type SerializedScreen } from "./nativeProtocol";
import { createNativeDom, DEFAULT_SIZE } from "./nativeSurfaceGeometry";
import { createNativeFocusQueue, type NativeFocusQueue, type NativeSurfaceInput } from "./nativeSurfaceInput";

export type NativeState = {
  id: string;
  surfaceId: string;
  readonly scope: string | undefined;
  disposed: boolean;
  attached: boolean;
  lost: boolean;
  parked: boolean;
  syncingFocusFromNative: boolean;
  nativeFocused: boolean;
  wantFocusOnVisible: boolean;
  hasFitted: boolean;
  needsImmediateFit: boolean;
  nativeVisible: boolean;
  restoring: boolean;
  desiredNativeFocus: boolean;
  lastWrite: number;
  drawnWrites: number;
  rectInFlight: boolean;
  rectDirty: boolean;
  rectDirtyForce: boolean;
  host: HTMLElement | null;
  currentSize: Size;
  crop: Size;
  engineSize: Size | null;
  fontSize: number;
  cellHeight: number;
  cellWidth: number;
  atBottom: boolean;
  lastScrollPlace: ScrollPlace | null;
  lastScrollRange: ScrollRange;
  cachedSelection: string;
  cursorKeys: boolean;
  cachedSerialized: SerializedScreen | null;
  cachedTurns: TurnRows[];
  cachedPlayLines: PlayLine[];
  lastPlayKey: string;
  lastSentRect: RectState | null;
  lastSentFont: FontConfig | null;
  lastProposal: { size: Size; rect: RectState } | null;
  rectFrame: number | null;
  movingFrame: number | null;
  fitTimer: ReturnType<typeof setTimeout> | null;
  restoreTimer: ReturnType<typeof setTimeout> | null;
  stopObservers: (() => void) | null;
  surfaceInput: NativeSurfaceInput;
  linkProbe: LinkProbe | null;
  readonly focusQueue: NativeFocusQueue;
  readonly element: HTMLDivElement;
  readonly surface: HTMLDivElement;
  readonly sentinel: HTMLDivElement;
  readonly scrollbar: HTMLDivElement;
  readonly reservedKeys: ReservedKeysFeed;
  readonly caller: NativeCaller;
  readonly probe: EchoProbe | undefined;
  readonly inputListeners: ((bytes: Uint8Array, userInput?: boolean) => void)[];
  readonly linkListeners: ((printed: Printed) => void)[];
  readonly scrollListeners: (() => void)[];
  readonly frameListeners: (() => void)[];
  readonly rowsListeners: ((rows: ViewRows) => void)[];
  readonly resizeListeners: ((size: Size) => void)[];
  readonly focusListeners: ((focused: boolean) => void)[];
  readonly unlisteners: UnlistenFn[];
  readonly hideNow: () => void;
};

export const createNativeState = (initialId: string, hideSurface: (state: NativeState) => void, probe?: EchoProbe, scope?: string): NativeState => {
  const fontSize = untrack(() => appSettings().fontSize) || DEFAULT_FONT_SIZE;
  const { element, surface, sentinel, scrollbar } = createNativeDom(initialId, appCopy.terminal);

  const state: NativeState = {
    id: initialId,
    surfaceId: allocateSurfaceId(initialId, scope),
    scope,
    disposed: false,
    attached: false,
    lost: false,
    parked: false,
    syncingFocusFromNative: false,
    nativeFocused: false,
    wantFocusOnVisible: false,
    hasFitted: false,
    needsImmediateFit: true,
    nativeVisible: false,
    restoring: false,
    desiredNativeFocus: false,
    lastWrite: 0,
    drawnWrites: 0,
    rectInFlight: false,
    rectDirty: false,
    rectDirtyForce: false,
    host: null,
    currentSize: { ...DEFAULT_SIZE },
    crop: { cols: 0, rows: 0 },
    engineSize: null,
    fontSize,
    cellHeight: Math.max(1, fontSize * terminalTokens.lineHeight),
    cellWidth: Math.max(1, fontSize * 0.6),
    atBottom: true,
    lastScrollPlace: null,
    lastScrollRange: { visibleRows: 0, totalRows: 0 },
    cachedSelection: "",
    cursorKeys: false,
    cachedSerialized: null,
    cachedTurns: [],
    cachedPlayLines: [],
    lastPlayKey: "",
    lastSentRect: null,
    lastSentFont: null,
    lastProposal: null,
    rectFrame: null,
    movingFrame: null,
    fitTimer: null,
    restoreTimer: null,
    stopObservers: null,
    surfaceInput: { cancelMove: () => {}, cancelScroll: () => {}, clearWebviewBlur: () => {}, holdForDeadKey: () => false, setHover: () => {}, deliverLink: (printed, emit) => emit(printed), clearInteractive: () => {} },
    focusQueue: createNativeFocusQueue((terminalId, focused) => callNativeNow("gpu_terminal_focus", { terminalId, focused })),
    element,
    surface,
    sentinel,
    scrollbar,
    reservedKeys: createReservedKeysFeed(sentinel, (keys) => { if (!state.disposed && state.attached) state.caller.fire("gpu_terminal_set_reserved_keys", { terminalId: state.surfaceId, keys }); }),
    caller: createNativeCaller(),
    probe,
    inputListeners: [],
    linkProbe: null,
    linkListeners: [],
    scrollListeners: [],
    frameListeners: [],
    rowsListeners: [],
    resizeListeners: [],
    focusListeners: [],
    unlisteners: [],
    hideNow: () => hideSurface(state),
  };

  return state;
};
