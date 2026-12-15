#!/usr/bin/env python3
"""Structured benchmark comparator & gate checker for the native GPU terminal.

Reads xterm baseline JSON (webkit-term-bench results.json and/or roundup perf-keystroke JSON)
and compares against native GPU terminal measurements, enforcing all P7 acceptance gates:
  - Idle keystroke p95 < 16.0 ms, 0 dropped keys
  - Flood keystroke p95 < 16.0 ms, 0 dropped keys
  - 120x40 GPU frame time p95 < 2.0 ms
  - 10x filled RSS < 100.0 MiB (vs xterm's 184.0 MiB)
  - Resize/reflow 10k lines < 5.0 ms

Usage:
    python3 tools/gpu-terminal-verify/bench_compare.py \\
      --baseline /private/var/folders/pl/h_yhfkss16gb172_5xbmf3340000gn/T/opencode/webkit-term-bench/results.json \\
      --native native-bench.json \\
      --strict
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

DEFAULT_BASELINE_PATH = Path(
    "/private/var/folders/pl/h_yhfkss16gb172_5xbmf3340000gn/T/opencode/webkit-term-bench/results.json"
)

# Default xterm baseline anchors when a baseline JSON omits a field
DEFAULT_XTERM_RSS_10X_MIB = 184.0

GATES = {
    "keystroke_idle_p95_ms": {"op": "<", "limit": 16.0, "unit": "ms", "label": "Idle keystroke p95"},
    "keystroke_idle_dropped": {"op": "==", "limit": 0, "unit": "keys", "label": "Idle keystroke drops"},
    "keystroke_flood_p95_ms": {"op": "<", "limit": 16.0, "unit": "ms", "label": "Flood keystroke p95"},
    "keystroke_flood_dropped": {"op": "==", "limit": 0, "unit": "keys", "label": "Flood keystroke drops"},
    "frame_time_120x40_p95_ms": {"op": "<", "limit": 2.0, "unit": "ms", "label": "120x40 GPU frame p95"},
    "rss_10x_filled_mib": {"op": "<", "limit": 100.0, "unit": "MiB", "label": "10x filled RSS"},
    "resize_reflow_10k_ms": {"op": "<", "limit": 5.0, "unit": "ms", "label": "Resize/reflow 10k lines"},
}


def _finite_number(val: object) -> float | None:
    if isinstance(val, bool) or not isinstance(val, (int, float)):
        return None
    f = float(val)
    return f if math.isfinite(f) else None


def extract_perf_keystroke_summary(data: dict) -> dict:
    """Extract worst-case p95, total dropped keys, and mean frame time from a perf-keystroke JSON report.

    Follows R21 semantics: every run in `reports` is judged separately; any run with an `error`
    or missing `p95`/`dropped` invalidates the observation.
    """
    reports = data.get("reports")
    if not isinstance(reports, list) or len(reports) == 0:
        raise ValueError("perf-keystroke JSON has no 'reports' array")

    worst_p95 = -1.0
    total_dropped = 0
    frame_times: list[float] = []
    run_p95s: list[float] = []

    for idx, run in enumerate(reports, start=1):
        if not isinstance(run, dict):
            raise ValueError(f"run {idx}: expected object")
        if run.get("error"):
            raise ValueError(f"run {idx}: invalid observation: {run['error']}")
        p95 = _finite_number(run.get("p95"))
        dropped = _finite_number(run.get("dropped"))
        if p95 is None or dropped is None:
            raise ValueError(f"run {idx}: missing finite 'p95' or 'dropped'")
        if p95 > worst_p95:
            worst_p95 = p95
        run_p95s.append(p95)
        total_dropped += int(dropped)
        ft = _finite_number(run.get("frame_ms"))
        if ft is not None:
            frame_times.append(ft)

    return {
        "runs": len(reports),
        "p95_ms": worst_p95,
        "run_p95s_ms": run_p95s,
        "dropped": total_dropped,
        "mean_frame_ms": (sum(frame_times) / len(frame_times)) if frame_times else None,
        "is_flood": any(isinstance(r, dict) and "flood" in r for r in reports),
    }


def load_baseline(path: Path | None, engine: str = "xtermWebgl") -> dict[str, float]:
    """Load baseline metrics from webkit-term-bench results.json or a perf-keystroke JSON."""
    baseline: dict[str, float] = {
        "rss_10x_filled_mib": DEFAULT_XTERM_RSS_10X_MIB,
    }
    if path is None or not path.exists():
        return baseline

    raw = json.loads(path.read_text(encoding="utf-8"))

    # Case 1: webkit-term-bench results.json
    if engine in raw and isinstance(raw[engine], dict):
        eng = raw[engine]
        ks = eng.get("keystroke_total_ms")
        if isinstance(ks, dict) and _finite_number(ks.get("p95")) is not None:
            baseline["keystroke_idle_p95_ms"] = float(ks["p95"])
        tf = eng.get("tui_frame_ms")
        if isinstance(tf, dict) and _finite_number(tf.get("p95")) is not None:
            baseline["frame_time_120x40_p95_ms"] = float(tf["p95"])
        if _finite_number(eng.get("rss_10x_filled_mib")) is not None:
            baseline["rss_10x_filled_mib"] = float(eng["rss_10x_filled_mib"])
        if _finite_number(eng.get("resize_reflow_10k_ms")) is not None:
            baseline["resize_reflow_10k_ms"] = float(eng["resize_reflow_10k_ms"])
        return baseline

    # Case 2: roundup perf-keystroke JSON
    if isinstance(raw, dict) and "reports" in raw:
        summary = extract_perf_keystroke_summary(raw)
        key = "keystroke_flood_p95_ms" if summary["is_flood"] else "keystroke_idle_p95_ms"
        baseline[key] = summary["p95_ms"]
        if summary["mean_frame_ms"] is not None:
            baseline["frame_time_120x40_p95_ms"] = summary["mean_frame_ms"]
        return baseline

    # Case 3: flat metric dictionary
    for k in GATES:
        val = _finite_number(raw.get(k))
        if val is not None:
            baseline[k] = val
    return baseline


def normalize_native_metrics(
    native_data: dict | None = None,
    idle_keystroke_data: dict | None = None,
    flood_keystroke_data: dict | None = None,
) -> dict[str, float]:
    """Normalize flat native metrics and/or perf-keystroke idle/flood JSONs into canonical gate keys."""
    metrics: dict[str, float] = {}

    if native_data:
        # Support direct flat keys
        for k in GATES:
            val = _finite_number(native_data.get(k))
            if val is not None:
                metrics[k] = val
        # Support nested perf-keystroke objects inside native_data
        if isinstance(native_data.get("idle_keystroke"), dict) and "reports" in native_data["idle_keystroke"]:
            s = extract_perf_keystroke_summary(native_data["idle_keystroke"])
            metrics["keystroke_idle_p95_ms"] = s["p95_ms"]
            metrics["keystroke_idle_dropped"] = float(s["dropped"])
        if isinstance(native_data.get("flood_keystroke"), dict) and "reports" in native_data["flood_keystroke"]:
            s = extract_perf_keystroke_summary(native_data["flood_keystroke"])
            metrics["keystroke_flood_p95_ms"] = s["p95_ms"]
            metrics["keystroke_flood_dropped"] = float(s["dropped"])

    if idle_keystroke_data is not None:
        s = extract_perf_keystroke_summary(idle_keystroke_data)
        metrics["keystroke_idle_p95_ms"] = s["p95_ms"]
        metrics["keystroke_idle_dropped"] = float(s["dropped"])

    if flood_keystroke_data is not None:
        s = extract_perf_keystroke_summary(flood_keystroke_data)
        metrics["keystroke_flood_p95_ms"] = s["p95_ms"]
        metrics["keystroke_flood_dropped"] = float(s["dropped"])

    return metrics


def evaluate_gates(
    native_metrics: dict[str, float],
    baseline: dict[str, float],
    strict: bool = False,
) -> dict:
    """Evaluate all P7 gates and compute baseline comparisons."""
    results: dict[str, dict] = {}
    failures: list[str] = []
    missing: list[str] = []

    for key, spec in GATES.items():
        limit = spec["limit"]
        op = spec["op"]
        base_val = baseline.get(key)

        if key not in native_metrics:
            missing.append(key)
            results[key] = {
                "label": spec["label"],
                "status": "missing",
                "actual": None,
                "limit": limit,
                "op": op,
                "unit": spec["unit"],
                "baseline": base_val,
            }
            if strict:
                failures.append(f"{key}: missing required measurement")
            continue

        actual = native_metrics[key]
        if op == "<":
            passed = actual < limit
        elif op == "==":
            passed = actual == limit
        else:
            raise ValueError(f"unsupported gate op: {op}")

        delta = round(actual - base_val, 3) if base_val is not None else None
        speedup = (
            round(base_val / actual, 2)
            if (base_val is not None and actual > 0)
            else None
        )

        if not passed:
            failures.append(f"{key}: {actual} {spec['unit']} fails {op} {limit} {spec['unit']}")

        results[key] = {
            "label": spec["label"],
            "status": "pass" if passed else "fail",
            "actual": actual,
            "limit": limit,
            "op": op,
            "unit": spec["unit"],
            "baseline": base_val,
            "delta_vs_baseline": delta,
            "speedup_vs_baseline": speedup,
        }

    overall_pass = len(failures) == 0 and (len(missing) == 0 if strict else len(native_metrics) > 0)
    if not strict and len(native_metrics) == 0:
        failures.append("no native metrics supplied")

    return {
        "passed": overall_pass,
        "strict": strict,
        "failures": failures,
        "missing": missing,
        "gates": results,
    }


def format_markdown(report: dict) -> str:
    """Render a compact Markdown comparison table for PRs and Pads."""
    lines = [
        "| Gate | Native | Budget | xterm Baseline | Ratio | Status |",
        "| --- | ---: | ---: | ---: | ---: | --- |",
    ]
    for key, row in report["gates"].items():
        unit = row["unit"]
        actual = f"{row['actual']} {unit}" if row["actual"] is not None else "—"
        budget = f"{row['op']} {row['limit']} {unit}"
        base = f"{row['baseline']} {unit}" if row["baseline"] is not None else "—"
        ratio = f"{row['speedup_vs_baseline']}x" if row.get("speedup_vs_baseline") is not None else "—"
        status = row["status"].upper()
        lines.append(f"| {row['label']} | {actual} | {budget} | {base} | {ratio} | {status} |")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Compare native GPU terminal benchmarks against xterm baseline and P7 gates.")
    parser.add_argument("--baseline", type=Path, default=DEFAULT_BASELINE_PATH, help="Baseline JSON (webkit-term-bench or perf-keystroke)")
    parser.add_argument("--baseline-engine", default="xtermWebgl", help="Engine key in webkit-term-bench JSON (default: xtermWebgl)")
    parser.add_argument("--native", type=Path, default=None, help="Native GPU terminal metrics JSON")
    parser.add_argument("--idle-keystroke", type=Path, default=None, help="Optional perf-keystroke idle JSON")
    parser.add_argument("--flood-keystroke", type=Path, default=None, help="Optional perf-keystroke flood JSON")
    parser.add_argument("--strict", action="store_true", help="Fail if any of the 7 gate metrics is missing")
    parser.add_argument("--markdown", action="store_true", help="Print Markdown table instead of JSON")
    args = parser.parse_args(argv)

    try:
        baseline = load_baseline(args.baseline, engine=args.baseline_engine)
        native_data = json.loads(args.native.read_text(encoding="utf-8")) if args.native else None
        idle_data = json.loads(args.idle_keystroke.read_text(encoding="utf-8")) if args.idle_keystroke else None
        flood_data = json.loads(args.flood_keystroke.read_text(encoding="utf-8")) if args.flood_keystroke else None
        native_metrics = normalize_native_metrics(native_data, idle_data, flood_data)
        report = evaluate_gates(native_metrics, baseline, strict=args.strict)
    except (OSError, ValueError, json.JSONDecodeError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 2

    if args.markdown:
        print(format_markdown(report))
    else:
        print(json.dumps(report, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
