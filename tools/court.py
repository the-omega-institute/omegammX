"""Inspect already verified MM0/MMB and compare immutable public signatures."""
import argparse
import json
import re
import tomllib
from pathlib import Path

OUTPUT = Path("target_universe")


def command(data, index):
    if index >= len(data):
        raise ValueError("truncated MMB command")
    tag = data[index]
    end = index + 1 + (0, 1, 2, 4)[tag >> 6]
    if end > len(data):
        raise ValueError("truncated MMB operand")
    return tag & 63, int.from_bytes(data[index + 1:end], "little"), end


def archive(source, data):
    # Only the prefix syntax accepted by the pinned L0 checker. Names come
    # from the checked spec, never from the optional MMB debug index.
    statements = re.sub(r"--[^\n]*", "", source).split(";")
    declarations = []
    names = set()
    for statement in statements:
        text = " ".join(statement.split())
        if text.startswith("axiom "):
            raise ValueError("zero-axiom policy forbids axioms")
        if not text.startswith("theorem "):
            continue
        if text.count("$") != 4:
            raise ValueError("zero-axiom profile requires one premise")
        match = re.match(r"(\w+) ([a-zA-Z_][a-zA-Z_0-9]*)\b", text)
        if not match or match[2] in names:
            raise ValueError(f"ambiguous assertion: {text}")
        names.add(match[2])
        declarations.append((match[2], text + ";"))

    # MM0B v1 proof stream. Resolve Thm/ThmSave through local helpers.
    # https://github.com/digama0/mm0/blob/0d414c0/mm0-c/mmb.md#proof-stream
    if len(data) < 40 or data[:5] != b"MM0B\1":
        raise ValueError("unsupported certificate")
    pos = int.from_bytes(data[24:28], "little")
    public, refs, dag = 0, [], {}
    while True:
        kind, length, cursor = command(data, pos)
        if not kind:
            break
        pos += length
        if pos < cursor or pos > len(data):
            raise ValueError("invalid MMB statement length")
        if kind in (4, 5, 13):  # sort, term, definition
            continue
        if kind not in (6, 14):
            raise ValueError("unsupported statement")
        deps = set()
        while cursor < pos:
            op, ref, cursor = command(data, cursor)
            if not op:
                break
            if op in (0x14, 0x15):
                if ref >= len(refs):
                    raise ValueError("forward proof reference")
                deps.update(refs[ref])
        if cursor != pos or data[pos - 1] != 0:
            raise ValueError("inconsistent proof stream")
        if kind == 14:
            refs.append(deps)
            continue
        if public >= len(declarations):
            raise ValueError("unmatched public declaration")
        name, signature = declarations[public]
        public += 1
        refs.append({name})
        dag[name] = {"signature": signature, "uses": sorted(deps)}
    if public != len(declarations) or not dag:
        raise ValueError("incomplete or empty theorem inventory")
    return dag


def check_history(previous, current):
    for name, entry in previous.items():
        if name not in current or current[name]["signature"] != entry["signature"]:
            raise ValueError(f"historical theorem removed or changed: {name}")


def check_report(report, expected, guarded=()):
    functions = report["functions"]
    if not expected or sorted(f["name"] for f in functions) != sorted(expected):
        raise ValueError("incomplete function inventory")
    for row in functions:
        if (report["diff_test"] != 5000 or row["cases"] < 5000 or
                row["nodes"] < 1 or row["obligations"] < row["nodes"]):
            raise ValueError(f"incomplete differential coverage: {row}")
        if row["name"] in guarded and (
                min(row["active"], row["fallback"]) < 1 or
                row["active"] + row["fallback"] != row["cases"]):
            raise ValueError(f"missing guard coverage: {row}")


def check_exports(dag, functions):
    expected = {f"{name}_{suffix}" for name in functions for suffix in ("witness", "sound")}
    if not expected or not expected.issubset(dag):
        raise ValueError(f"missing witness or result: {sorted(expected - dag.keys())}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--previous", type=Path, required=True)
    args = parser.parse_args()
    dag = archive((OUTPUT / "universe.mm0").read_text(),
                  (OUTPUT / "universe.mmb").read_bytes())
    check_exports(dag, tomllib.loads(Path("Omega.toml").read_text())["functions"])
    check_history(json.loads(args.previous.read_text()), dag)
    path = OUTPUT / "theorem_dag.json"
    path.write_text(json.dumps(dag, sort_keys=True, indent=2) + "\n")
    if path.read_bytes() != Path("theorem_dag.json").read_bytes():
        raise ValueError(f"update the checked-in inventory from {path}")
    print(f"Validated {len(dag)} public signatures and their proof dependencies")


if __name__ == "__main__":
    main()
