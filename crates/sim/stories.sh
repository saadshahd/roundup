#!/usr/bin/env bash
set -uo pipefail
sim=$1 logs=$2.probe
"$sim" run --scenario by_hand --seed 7 --at 6146 --fault kill-before --logs "$logs" --trace "$logs.trace" 2>&1 | tail -4
db=$(find "$logs" -name project.db | head -1)
echo "PROBE rupdlog"; cat "$logs/data/rupd.log" | cut -c1-400
echo "PROBE db $db"
python3 -I - "$db" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
names = [r[0] for r in db.execute("select name from sqlite_master where type='table'")]
print("tables", " ".join(names))
for t in names:
    if not any(k in t for k in ("instruction", "message", "order", "typed", "first")) or "fts" in t:
        continue
    cols = [c[1] for c in db.execute(f"pragma table_info({t})")]
    print("TABLE", t, cols)
    for row in db.execute(f"select * from {t} limit 60"):
        print("  ", [str(v)[:50].replace("\n", " ") for v in row])
PY
echo "PROBE transcripts"
python3 -I - "$logs" <<'PY'
import json, pathlib, sys
for f in sorted(pathlib.Path(sys.argv[1]).rglob("*.jsonl")):
    print("FILE", f.name)
    for line in f.read_text().splitlines():
        d = json.loads(line)
        a = d.get("attachment") or d.get("message") or {}
        text = str(a.get("prompt") or a.get("content") or a)
        print("  ", d.get("timestamp"), d.get("type"), a.get("type"), text.replace("\n", " ")[:260])
PY
echo "PROBE trace"; cut -c1-300 "$logs.trace"
