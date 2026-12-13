#!/usr/bin/env python3
"""Build in one checkout, verify in a clean one containing only the bundle."""
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

from court import OUTPUT, check_report


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def checkout(work, repo, rev):
    if not re.fullmatch("[0-9a-f]{40}", rev):
        raise ValueError(f"{repo}: missing exact revision")
    path = work / repo.split("/")[1]
    run("git", "init", "-q", path)
    run("git", "fetch", "--quiet", "--depth=1", f"https://github.com/{repo}.git",
        rev, cwd=path)
    run("git", "checkout", "--quiet", "--detach", rev, cwd=path)
    return path


def build(work, lock, genesis):
    lang = checkout(work, "the-omega-institute/omegalang", lock["omegalang"])
    mm = checkout(work, "the-omega-institute/mm0", lock["mm0_rs"]) / "mm0-rs"
    run("cargo", "build", "--locked", "--release", cwd=lang)
    run("cargo", "build", "--locked", "--no-default-features", "--bin", "mm0-rs",
        cwd=mm, env=os.environ | {"CARGO_PROFILE_DEV_OPT_LEVEL": "0"})
    sources = [Path(p).read_text() for p in lock["packages"]]
    (work / "workspace.omega").write_text("\n".join(sources))
    compiler = lang / "target/release/omegalang"
    path = str(mm / "target/debug") + os.pathsep + os.environ["PATH"]
    run(compiler, "build", "--workspace", "--diff-test=5000",
        f"--genesis={genesis}", "--out-dir=out", cwd=work,
        env=os.environ | {"PATH": path})
    out = work / "out"
    report = json.loads((out / "report.json").read_text())
    check_report(report, lock["functions"], lock["guarded"])
    print(report, flush=True)
    cargo = out / "cargo_ws"
    (cargo / "src").mkdir(parents=True)
    (out / "impl.rs").rename(cargo / "src/main.rs")
    (cargo / "Cargo.toml").write_text(
        '[package]\nname = "omega_science"\nversion = "0.1.0"\nedition = "2021"\n')
    run("cargo", "check", "--offline", "--target-dir", work / "compiled", cwd=cargo)
    OUTPUT.mkdir(exist_ok=True)
    shutil.copytree(cargo, OUTPUT / "cargo_ws", dirs_exist_ok=True)
    for source, name in [("target.mm0", "universe.mm0"), ("proof.mmb", "universe.mmb"),
                         ("report.json", "report.json")]:
        shutil.copyfile(out / source, OUTPUT / name)


def verify(work, lock, kernel, genesis):
    # This path has no compiler dependency. Bundles are inputs, never executables.
    run("cargo", "build", "--release", "--locked", "-p", "omegamm0-cli", cwd=kernel)
    spec, proof = OUTPUT / "universe.mm0", OUTPUT / "universe.mmb"
    run(kernel / "target/release/omegamm0-cli", "verify", "--genesis", genesis,
        "--target", spec, "--proof", proof, "--require-witness")
    official = checkout(work, "digama0/mm0", lock["mm0_c"])
    verifier = work / "mm0-c"
    run("gcc", "-O2", official / "mm0-c/main.c", "-o", verifier)
    with spec.open("rb") as source:
        run(verifier, proof, stdin=source)


def main(action):
    lock = tomllib.loads(Path("Omega.toml").read_text())
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp).resolve()
        kernel = checkout(work, "the-omega-institute/omegamm0", lock["omegamm0"])
        genesis = kernel / "spec/genesis.mm0"
        if hashlib.sha256(genesis.read_bytes()).hexdigest() != lock["genesis_sha256"]:
            raise ValueError("genesis digest mismatch")
        if action == "build":
            build(work, lock, genesis)
        else:
            verify(work, lock, kernel, genesis)


if __name__ == "__main__":
    if sys.argv[1:] == ["--version"]:
        print("science-universe 1")
        sys.exit(0)
    if sys.argv[1:] not in (["build"], ["verify"]):
        sys.exit("usage: python3 tools/universe.py build|verify")
    main(sys.argv[1])
