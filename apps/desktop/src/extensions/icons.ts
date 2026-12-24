import type { Component } from "solid-js";
import type { Icon } from "@contracts/extension/Icon";
import type { Settling } from "@contracts/extension/Settling";
import ArrowRight from "@lucide/solid/icons/arrow-right";
import ArrowUpRight from "@lucide/solid/icons/arrow-up-right";
import ArrowUpToLine from "@lucide/solid/icons/arrow-up-to-line";
import CircleCheck from "@lucide/solid/icons/circle-check";
import CircleStop from "@lucide/solid/icons/circle-stop";
import CircleX from "@lucide/solid/icons/circle-x";
import Clock from "@lucide/solid/icons/clock";
import ClockArrowLeft from "@lucide/solid/icons/clock-arrow-left";
import Contrast from "@lucide/solid/icons/contrast";
import Diff from "@lucide/solid/icons/diff";
import File from "@lucide/solid/icons/file";
import FileDiff from "@lucide/solid/icons/file-diff";
import FlaskConical from "@lucide/solid/icons/flask-conical";
import Gauge from "@lucide/solid/icons/gauge";
import GitPullRequest from "@lucide/solid/icons/git-pull-request";
import Hourglass from "@lucide/solid/icons/hourglass";
import ListChecks from "@lucide/solid/icons/list-checks";
import LoaderCircle from "@lucide/solid/icons/loader-circle";
import MessageCircle from "@lucide/solid/icons/message-circle";
import MessageCircleQuestionMark from "@lucide/solid/icons/message-circle-question-mark";
import MessageSquareDiff from "@lucide/solid/icons/message-square-diff";
import MessageSquareText from "@lucide/solid/icons/message-square-text";
import Play from "@lucide/solid/icons/play";
import RefreshCw from "@lucide/solid/icons/refresh-cw";
import RotateCcw from "@lucide/solid/icons/rotate-ccw";
import ScrollText from "@lucide/solid/icons/scroll-text";
import Scale from "@lucide/solid/icons/scale";
import ScanEye from "@lucide/solid/icons/scan-eye";
import Search from "@lucide/solid/icons/search";
import Sparkles from "@lucide/solid/icons/sparkles";
import Split from "@lucide/solid/icons/split";
import SquarePen from "@lucide/solid/icons/square-pen";
import SquareStop from "@lucide/solid/icons/square-stop";
import SquareTerminal from "@lucide/solid/icons/square-terminal";
import TriangleExclamationPoint from "@lucide/solid/icons/triangle-exclamation-point";
import Undo2 from "@lucide/solid/icons/undo-2";
import Wrench from "@lucide/solid/icons/wrench";
import X from "@lucide/solid/icons/x";

type Drawing = Component<{ size?: number; "aria-hidden"?: "true" }>;

export const icons: Record<Icon, Drawing> = {
  "scan-eye": ScanEye, "list-checks": ListChecks, "file-diff": FileDiff, "message-square-text": MessageSquareText, scale: Scale,
  "square-terminal": SquareTerminal, file: File, "triangle-alert": TriangleExclamationPoint, gauge: Gauge, history: ClockArrowLeft,
  "message-circle-question": MessageCircleQuestionMark, split: Split, search: Search, "flask-conical": FlaskConical, "circle-check": CircleCheck,
  "circle-x": CircleX, contrast: Contrast, "rotate-ccw": RotateCcw, "message-square-diff": MessageSquareDiff, "square-pen": SquarePen,
  "square-stop": SquareStop, "git-pull-request": GitPullRequest, wrench: Wrench,
  "loader-circle": LoaderCircle, clock: Clock, hourglass: Hourglass,
  "circle-stop": CircleStop, x: X, diff: Diff, "message-circle": MessageCircle, "scroll-text": ScrollText, "undo-2": Undo2,
  "arrow-right": ArrowRight, "arrow-up-right": ArrowUpRight, "arrow-up-to-line": ArrowUpToLine, play: Play, "refresh-cw": RefreshCw, sparkles: Sparkles,
};

export const choiceIcon = (run: Settling | null | undefined): Icon => run === "find" ? "search" : run === "spike" ? "flask-conical" : "split";

export const stepState = (index: number, at: number, passed: readonly number[]): "now" | "past" | "later" => index === at ? "now" : passed.includes(index) ? "past" : "later";
