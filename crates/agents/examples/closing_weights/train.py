"""Rebuild crates/agents/src/closing/weights.bin from last messages two readers labelled (A7180j).

uv run --with scikit-learn==1.10.0 train.py --messages closing.jsonl --first 'a*.out.jsonl' --second 'b*.out.jsonl' [--out weights.bin]

--messages: JSON lines with `id`, `person` and `text`. --first, --second: globs of JSON lines with `id`, `label`
(`asks` or `report`) and `asks`, the sentence that asks. A message the readers disagree on is left out.
Prints what a person's messages get from weights that never saw that person; writes the weights only with --out.
"""

import argparse
import glob
import json
import re
import subprocess
import warnings
from collections import Counter
from hashlib import sha1
from pathlib import Path

import numpy as np
from scipy.sparse import csr_matrix
from sklearn.exceptions import ConvergenceWarning
from sklearn.linear_model import LogisticRegression

warnings.filterwarnings("ignore", category=FutureWarning)
warnings.filterwarnings("error", category=ConvergenceWarning)

ROOT = Path(__file__).resolve().parents[4]
BUCKETS = 1 << 13
UNIT = 1024
FOLDS = 5
STRENGTH = 0.3
SURE = 0.8


def rows(pattern):
    return [
        json.loads(line)
        for path in sorted(glob.glob(pattern))
        for line in open(path)
        if line.strip()
    ]


def plain(text):
    return re.sub(r"[\W_]+", "", re.sub(r"`[^`]*`", "", text.lower()))


def read_by_rust(messages):
    command = [
        "cargo",
        "run",
        "-q",
        "-p",
        "agents",
        "--example",
        "closing_weights",
        "--",
        "buckets",
    ]
    lines = "\n".join(json.dumps({"id": m["id"], "text": m["text"]}) for m in messages)
    done = subprocess.run(
        command, cwd=ROOT, input=lines, capture_output=True, text=True, check=True
    )
    return [json.loads(line) for line in done.stdout.splitlines()]


def labelled(messages, first, second):
    first, second = (
        {row["id"]: row for row in rows(pattern)} for pattern in (first, second)
    )
    agreed = [
        m
        for m in rows(messages)
        if first.get(m["id"], {}).get("label")
        == second.get(m["id"], {"label": 0})["label"]
    ]
    for message, read in zip(agreed, read_by_rust(agreed), strict=True):
        quotes = [plain(reader[message["id"]]["asks"]) for reader in (first, second)]
        asks = first[message["id"]]["label"] == "asks"
        offer = not asks and ends_with_question(message["text"])
        sentences = [s["buckets"] for s in read["sentences"]]
        asked = [
            any(is_part(plain(s["text"]), quote) for quote in quotes)
            for s in read["sentences"]
        ]
        yield {
            "person": message["person"],
            "asks": asks or offer,
            "rules": read["rules"],
            "sentences": sentences,
            "examples": []
            if offer
            else [(s, asks) for s, hit in zip(sentences, asked) if hit or not asks],
        }


def ends_with_question(text):
    """A report that ends by asking is an ask in the scenario (A7180a), whatever the readers' rule says."""
    line = [line for line in text.splitlines() if line.strip()][-1]
    return re.sub(r"[^\w?？.!:。`]+$", "", line).endswith(("?", "？"))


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
        (row, bucket, 1 if adds else -1)
        for row, s in enumerate(sentences)
        for bucket, adds in s
    ]
    row, bucket, value = zip(*cells)
    return csr_matrix(
        (np.array(value, float), (row, bucket)), shape=(len(sentences), BUCKETS)
    )


def fit(messages):
    sentences, asked = zip(*(example for m in messages for example in m["examples"]))
    model = LogisticRegression(
        C=STRENGTH, max_iter=1000, class_weight={True: 3, False: 1}
    )
    return model.fit(matrix(sentences), asked)


def likeliest(model, messages):
    return [
        max(model.decision_function(matrix(m["sentences"])), default=-9)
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
    scale = LogisticRegression(C=1000).fit(np.array(scores).reshape(-1, 1), asks)
    slope, start = scale.coef_[0][0], scale.intercept_[0]
    model = fit(messages)
    out = model.coef_[0] * slope
    out[0] = model.intercept_[0] * slope + start
    return np.clip(np.rint(out * UNIT), -32768, 32767).astype("<i2")


def verdict(message, table):
    if message["rules"] is not None:
        return "asks" if isinstance(message["rules"], dict) else message["rules"]
    sums = [
        sum(int(table[b]) * (1 if adds else -1) for b, adds in s) + int(table[0])
        for s in message["sentences"]
    ]
    odds, sure = max(sums, default=-UNIT * 9) / UNIT, np.log(SURE / (1 - SURE))
    return "asks" if odds >= sure else "reports" if odds <= -sure else "unclear"


def main():
    args = argparse.ArgumentParser()
    for name in ("--messages", "--first", "--second"):
        args.add_argument(name, required=True)
    args.add_argument("--out", type=Path)
    args = args.parse_args()
    messages = with_folds(list(labelled(args.messages, args.first, args.second)))
    total = Counter()
    for train, held in left_out(messages):
        table = weights(train)
        seen = Counter(
            ("asks" if m["asks"] else "reports", verdict(m, table)) for m in held
        )
        total += seen
        print(f"fold {held[0]['fold']}:", shown(seen))
    print("all:", shown(total))
    if args.out:
        args.out.write_bytes(weights(messages).tobytes())


def shown(seen):
    asks, reports = (
        sum(n for (truth, _), n in seen.items() if truth == kind)
        for kind in ("asks", "reports")
    )
    return (
        f"{seen['asks', 'reports']} of {asks} asks missed, {seen['asks', 'unclear']} left to the model; "
        f"{seen['reports', 'asks']} of {reports} reports false, {seen['reports', 'unclear']} left to the model"
    )


if __name__ == "__main__":
    main()
