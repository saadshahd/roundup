"""Rebuild crates/agents/src/closing/weights.bin from last messages two readers labelled (A7180j).

uv run --with scikit-learn==1.10.0 train.py --messages pool.jsonl --labels labels.jsonl
    [--kept-out people.json] [--test] [--out weights.bin]

--messages: JSON lines with `id`, `person` and `text`. --labels: JSON lines with `id`, `label` (`asks`, `report` or
`disputed`, which is left out), `sentences` that ask, and `why`, which holds `plain` for a message picked at random.
--kept-out: a JSON list of people never learned from. Prints what a person's messages get from weights that never saw
that person, people not kept out; --test prints the people kept out instead. Writes the weights and agreement.json,
which a Rust test compares with its own reading, only with --out.
"""

import argparse
import json
import re
import subprocess
import warnings
from collections import Counter
from hashlib import sha1
from math import sqrt
from pathlib import Path

import numpy as np
from scipy.sparse import csr_matrix
from sklearn.exceptions import ConvergenceWarning
from sklearn.linear_model import LogisticRegression

warnings.filterwarnings("error", category=ConvergenceWarning)

ROOT = Path(__file__).resolve().parents[4]
BUCKETS = 1 << 17
UNIT = 1024
FOLDS = 5
PENALTY = 10
ASKS = np.log(0.92 / 0.08)
REPORTS = np.log(0.2 / 0.8)
AGREEMENT = ROOT / "crates/agents/src/closing/agreement.json"


def rows(path):
    return [json.loads(line) for line in open(path) if line.strip()]


def plain(text):
    return re.sub(r"[\W_]+", "", re.sub(r"`[^`]*`", "", text.lower()))


def read_by_rust(messages):
    command = "cargo run -q -p agents --example closing_weights -- buckets".split()
    lines = "\n".join(json.dumps({"id": m["id"], "text": m["text"]}) for m in messages)
    done = subprocess.run(
        command, cwd=ROOT, input=lines, capture_output=True, text=True, check=True
    )
    return [json.loads(line) for line in done.stdout.splitlines()]


def labelled(messages, labels):
    labels = {row["id"]: row for row in rows(labels) if row["label"] != "disputed"}
    agreed = [m for m in rows(messages) if m["id"] in labels]
    for message, read in zip(agreed, read_by_rust(agreed), strict=True):
        label = labels[message["id"]]
        asks = label["label"] == "asks"
        quotes = [plain(quote) for quote in label["sentences"] or [label["asks"]]]
        yield {
            "person": message["person"],
            "random": "plain" in (label.get("why") or []),
            "asks": asks,
            "rules": read["rules"],
            "sentences": [s["buckets"] for s in read["sentences"]],
            "examples": [
                (s["buckets"], asks)
                for s in read["sentences"]
                if not asks or any(is_part(plain(s["text"]), quote) for quote in quotes)
            ],
        }


def is_part(sentence, quote):
    return len(sentence) > 1 and (
        sentence in quote or (len(quote) > 3 and quote in sentence)
    )


def with_folds(messages):
    size, load, fold = Counter(m["person"] for m in messages), [0] * FOLDS, {}
    for person in sorted(
        size,
        key=lambda p: (-size[p], sha1(p.encode(), usedforsecurity=False).hexdigest()),
    ):
        fold[person] = load.index(min(load))
        load[fold[person]] += size[person]
    return [m | {"fold": fold[m["person"]]} for m in messages]


def matrix(sentences):
    cells = [
        (row, bucket, 1.0 if adds else -1.0)
        for row, s in enumerate(sentences)
        for bucket, adds in s
    ]
    row, bucket, value = zip(*cells)
    return csr_matrix((value, (row, bucket)), shape=(len(sentences), BUCKETS))


def fit(messages):
    sentences, asked = zip(*(example for m in messages for example in m["examples"]))
    model = LogisticRegression(alpha=PENALTY, max_iter=1000)
    return model.fit(matrix(sentences), asked)


def likeliest(model, messages):
    return [
        max(model.decision_function(matrix(m["sentences"])))
        if m["sentences"]
        else -9
        for m in messages
    ]


def left_out(messages):
    for fold in sorted({m["fold"] for m in messages}):
        yield (
            [m for m in messages if m["fold"] != fold],
            [m for m in messages if m["fold"] == fold],
        )


def weights(messages):
    """The model's weights, scaled so that a sentence's sum is the log odds that the message asks."""
    unread = [
        (score, m["asks"])
        for train, held in left_out(messages)
        for m, score in zip(held, likeliest(fit(train), held))
        if m["rules"] is None
    ]
    scores, asks = zip(*unread)
    scale = LogisticRegression(alpha=0.001).fit(np.array(scores).reshape(-1, 1), asks)
    slope, start = scale.coef_[0][0], scale.intercept_[0]
    model = fit(messages)
    out = model.coef_[0] * slope
    out[0] = model.intercept_[0] * slope + start
    return np.clip(np.rint(out * UNIT), -32768, 32767).astype("<i2")


def odds(message, table):
    return [
        (sum(int(table[b]) * (1 if adds else -1) for b, adds in s) + int(table[0]))
        / UNIT
        for s in message["sentences"]
    ]


def verdict(message, table):
    if message["rules"] is not None:
        return "asks" if isinstance(message["rules"], dict) else "reports"
    likeliest = max(odds(message, table), default=REPORTS)
    if likeliest >= ASKS:
        return "asks"
    return "unclear" if likeliest > REPORTS else "reports"


def agreement(table):
    """The made-up messages of agreement.json with what this script reads, which a Rust test compares."""
    texts = [m["text"] for m in json.loads(AGREEMENT.read_text())]
    read = read_by_rust([{"id": n, "text": text} for n, text in enumerate(texts)])
    messages = [m | {"sentences": [s["buckets"] for s in m["sentences"]]} for m in read]
    return [
        {"text": text, "odds": odds(m, table), "verdict": verdict(m, table)}
        for text, m in zip(texts, messages, strict=True)
    ]


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--messages", required=True)
    args.add_argument("--labels", required=True)
    args.add_argument("--kept-out", type=Path)
    args.add_argument("--test", action="store_true")
    args.add_argument("--out", type=Path)
    args = args.parse_args()
    kept_out = json.loads(args.kept_out.read_text()) if args.kept_out else []
    messages = list(labelled(args.messages, args.labels))
    learned = with_folds([m for m in messages if m["person"] not in kept_out])
    if args.test:
        table = weights(learned)
        show([(m, verdict(m, table)) for m in messages if m["person"] in kept_out])
    else:
        tables = [(held, weights(train)) for train, held in left_out(learned)]
        show([(m, verdict(m, table)) for held, table in tables for m in held])
    if args.out:
        table = weights(learned)
        args.out.write_bytes(table.tobytes())
        made = json.dumps(agreement(table), ensure_ascii=False, indent=1)
        AGREEMENT.write_text(made + "\n")


def show(read):
    for kind, random in (("picked at random", True), ("picked as hard", False)):
        for truth in (True, False):
            verdicts = [v for m, v in read if (m["random"], m["asks"]) == (random, truth)]
            wrong, name = ("reports", "asks") if truth else ("asks", "reports")
            print(
                f"{kind}, {name}: wrong {share([v == wrong for v in verdicts])},",
                f"left to the model {share([v == 'unclear' for v in verdicts])}",
            )


def share(hits, z=1.96):
    """The share that hits, with Wilson's 95% interval."""
    count, size = int(sum(hits)), len(hits)
    if not size:
        return "0 of 0"
    middle = (count / size + z * z / size / 2) / (1 + z * z / size)
    half = z * sqrt(count / size * (1 - count / size) / size + (z / size / 2) ** 2)
    half /= 1 + z * z / size
    return f"{count} of {size} ({count / size:.1%}, {max(0, middle - half):.1%} to {middle + half:.1%})"


if __name__ == "__main__":
    main()
