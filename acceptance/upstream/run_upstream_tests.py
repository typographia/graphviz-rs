#!/usr/bin/env python3
"""Run the pinned upstream Graphviz pytest regression suite against graphviz-rs.

Usage:
  python3 acceptance/upstream/run_upstream_tests.py [--update-baseline]
      [--python /path/to/python] [--upstream /path/to/graphviz-16.1.3]
      [--dot target/release/dot] [--write-report acceptance/upstream/BASELINE.md]

Requires pytest, pexpect and Pillow in the selected Python environment
(see acceptance/upstream/requirements.txt).  The upstream source tree is the
same pinned 16.1.3 checkout used by cross-validate/SETUP.md.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
ENGINES = ("dot", "neato", "fdp", "sfdp", "twopi", "circo", "osage", "patchwork")
DEFAULT_TESTS = (
    "tests/test_regression.py",
    "tests/test_misc.py",
    "tests/test_tools.py",
    "tests/test_examples.py",
    "tests/test_c_utils.py",
)


def _reason(detail: str) -> str:
    d = detail.replace("\n", " ")
    if "not recognized" in d or "not implemented" in d:
        return "unsupported format/feature (upstream test expects a format not implemented by graphviz-rs)"
    if "exit status 101" in d or "panicked at" in d:
        return "runtime panic/exit 101 on upstream edge-case input"
    if "CalledProcessError" in d:
        return "nonzero CLI exit / unsupported behavior on upstream regression fixture"
    if "AssertionError" in d:
        return "upstream assertion differs from pinned port behavior"
    if "tclsh" in d or "Tcl" in d:
        return "Tcl binding not supported (future: rtcl integration)"
    return d[:160]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--python", default=os.environ.get("PYTHON", sys.executable))
    ap.add_argument(
        "--upstream",
        default=os.environ.get(
            "GV_UPSTREAM", str(Path.home() / "src.svg" / "graphviz-16.1.3")
        ),
    )
    ap.add_argument("--dot", default=os.environ.get("GV_DOT", str(REPO / "target/release/dot")))
    ap.add_argument(
        "--gvgen",
        default=os.environ.get("GV_GVGEN", str(REPO / "target/release/gvgen")),
    )
    ap.add_argument(
        "--ccomps",
        default=os.environ.get("GV_CCOMPS", str(REPO / "target/release/ccomps")),
    )
    ap.add_argument(
        "--edgepaint",
        default=os.environ.get(
            "GV_EDGEPAINT", str(REPO / "target/release/edgepaint")
        ),
    )
    ap.add_argument(
        "--gvmap",
        default=os.environ.get("GV_GVMAP", str(REPO / "target/release/gvmap")),
    )
    ap.add_argument("--baseline", default=str(HERE / "baseline.json"))
    ap.add_argument("--update-baseline", action="store_true")
    ap.add_argument("--write-report", default="")
    ap.add_argument("--tests", nargs="*", default=list(DEFAULT_TESTS))
    args = ap.parse_args()

    upstream = Path(args.upstream).resolve()
    if not (upstream / "tests" / "test_regression.py").exists():
        print(
            f"error: upstream Graphviz source not found at {upstream}; "
            "set --upstream/GV_UPSTREAM (see cross-validate/SETUP.md)",
            file=sys.stderr,
        )
        return 2
    dot = Path(args.dot)
    if not dot.exists():
        print(f"error: dot binary not found at {dot}", file=sys.stderr)
        return 2

    with tempfile.TemporaryDirectory(prefix="gv-acceptance-") as td:
        td = Path(td)
        bindir = td / "bin"
        bindir.mkdir()
        for e in ENGINES:
            (bindir / e).symlink_to(dot.resolve())
        # Graphviz's `nop` executable is a pretty-printer, not a layout binary.
        shutil.copy2(HERE / "shims" / "nop", bindir / "nop")
        os.chmod(bindir / "nop", 0o755)
        gvgen = Path(args.gvgen)
        if gvgen.exists():
            (bindir / "gvgen").symlink_to(gvgen.resolve())
        else:
            print(f"warning: gvgen binary not found at {gvgen}", file=sys.stderr)
        for tool, path in (
            ("ccomps", args.ccomps),
            ("edgepaint", args.edgepaint),
            ("gvmap", args.gvmap),
        ):
            tool_path = Path(path)
            if tool_path.exists():
                (bindir / tool).symlink_to(tool_path.resolve())
            else:
                print(
                    f"warning: {tool} binary not found at {tool_path}",
                    file=sys.stderr,
                )
        # Python gvpr compatibility implementation (no binary build needed).
        gvpr_py = REPO / "acceptance" / "python" / "gvpr.py"
        if gvpr_py.exists():
            import shlex
            wrapper = bindir / "gvpr"
            wrapper.write_text(
                "#!/bin/sh\nexec "
                + shlex.quote(args.python)
                + " "
                + shlex.quote(str(gvpr_py))
                + ' "$@"\n',
                encoding="utf-8",
            )
            os.chmod(wrapper, 0o755)

        result_path = td / "results.json"
        env = os.environ.copy()
        env["PATH"] = f"{bindir}{os.pathsep}{env.get('PATH', '')}"
        env["PYTHONPATH"] = f"{HERE}{os.pathsep}{env.get('PYTHONPATH', '')}"
        env["PYTHONDONTWRITEBYTECODE"] = "1"
        env["GV_UPSTREAM"] = str(upstream)
        env["GV_DOT"] = str(dot.resolve())
        env["GV_ACCEPTANCE_RESULT"] = str(result_path)
        baseline_path = Path(args.baseline)
        if args.update_baseline or not baseline_path.exists():
            env.pop("GV_ACCEPTANCE_BASELINE", None)
        else:
            env["GV_ACCEPTANCE_BASELINE"] = str(baseline_path)

        cmd = [
            args.python,
            "-m",
            "pytest",
            "-q",
            "-p",
            "no:cacheprovider",
            "-p",
            "gv_acceptance_plugin",
            "-m",
            "not slow",
            *args.tests,
        ]
        print("+", " ".join(cmd), f"(cwd={upstream})")
        proc = subprocess.run(cmd, cwd=upstream, env=env, check=False)
        reports = {}
        if result_path.exists():
            reports = json.loads(result_path.read_text(encoding="utf-8"))["reports"]
        # Python gv binding compatibility smoke (upstream tclpkg/gv/test.py)
        python_binding_ok = True
        gv_test = upstream / "tclpkg" / "gv" / "test.py"
        if gv_test.exists():
            env2 = env.copy()
            env2["PYTHONPATH"] = f"{REPO / 'acceptance' / 'python'}{os.pathsep}{env2.get('PYTHONPATH', '')}"
            p_gv = subprocess.run(
                [args.python, str(gv_test)],
                cwd=gv_test.parent,
                env=env2,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                check=False,
            )
            python_binding_ok = p_gv.returncode == 0
            print(f"python gv compat (upstream tclpkg/gv/test.py): {'OK' if python_binding_ok else 'FAILED'}")

    # Reports are per-nodeid final outcomes.  `failed` is a hard failure
    # (including upstream strict-XPASS).  `xfail` includes both upstream xfails
    # and baseline-pinned known failures.
    failed = {k: v for k, v in reports.items() if v.get("outcome") == "failed"}
    xpassed = [k for k, v in reports.items() if v.get("outcome") == "xpassed"]
    passed = sum(1 for v in reports.values() if v.get("outcome") == "passed")
    skipped = sum(1 for v in reports.values() if v.get("outcome") == "skipped")
    xfailed = sum(1 for v in reports.values() if v.get("outcome") == "xfail")

    if args.update_baseline:
        old = {}
        if baseline_path.exists():
            try:
                old = json.loads(baseline_path.read_text(encoding="utf-8")).get(
                    "known_failures", {}
                )
            except Exception:
                old = {}
        known = {}
        for nodeid, info in sorted(failed.items()):
            known[nodeid] = old.get(nodeid) or _reason(str(info.get("detail", "")))
        baseline = {
            "schema": 1,
            "upstream_version": "16.1.3",
            "tests": args.tests,
            "known_failures": known,
        }
        if baseline_path.exists():
            try:
                prev = json.loads(baseline_path.read_text(encoding="utf-8"))
                if "reference_allocator_note" in prev:
                    baseline["reference_allocator_note"] = prev["reference_allocator_note"]
            except Exception:
                pass
        baseline_path.write_text(json.dumps(baseline, indent=2) + "\n", encoding="utf-8")
        print(f"updated {baseline_path}: {len(known)} known failures")
        print(f"summary: passed={passed} failed={len(failed)} skipped={skipped} xfailed={xfailed} xpassed={len(xpassed)}")
        return 0

    baseline = {}
    baseline_doc = {}
    if baseline_path.exists():
        baseline_doc = json.loads(baseline_path.read_text(encoding="utf-8"))
        baseline = baseline_doc.get("known_failures", {})
    new_failures = {k: v for k, v in failed.items() if k not in baseline}
    fixed = sorted(
        k
        for k in baseline
        if reports.get(k, {}).get("outcome") in ("passed", "xpassed")
    )
    # Known failures include both baseline entries still failing (xfailed by
    # the plugin) and any baseline entry that hard-failed (e.g. upstream strict
    # xfail reported as XPASS).
    known_now = [k for k in baseline if reports.get(k, {}).get("outcome") in ("failed", "xfail")]
    print(
        f"summary: passed={passed} known_failures={len(known_now)} new_failures={len(new_failures)} "
        f"fixed={len(fixed)} skipped={skipped} xfailed={xfailed} xpassed={len(xpassed)}"
    )
    for k, v in sorted(new_failures.items()):
        print(f"NEW FAILURE {k}: {_reason(str(v.get('detail', '')))}")
    for k in fixed:
        print(f"FIXED (baseline can shrink): {k}")
    if not python_binding_ok:
        print("PYTHON BINDING COMPAT TEST FAILED")
    if args.write_report:
        lines = [
            "# Upstream Graphviz pytest acceptance baseline",
            "",
            f"- upstream: {args.upstream} (16.1.3)",
            f"- command: `python -m pytest -q -m 'not slow' {' '.join(args.tests)}`",
            f"- outcome: passed={passed}, known_failures={len(known_now)}, new_failures={len(new_failures)}, skipped={skipped}, xfailed={xfailed}, xpassed={len(xpassed)}",
            "- plugin scope skips: unsupported formats/tools, C ABI/plugin tests, Tcl (`tclsh` blocked; see ../tcl/README.md), and allocator-sensitive byte oracles",
            f"- python gv compatibility (upstream tclpkg/gv/test.py): {'OK' if python_binding_ok else 'FAILED'}",
            "",
        ]
        if baseline_doc.get("reference_allocator_note"):
            lines += [
                "## Allocator-dependent reference (REF_NONDET)",
                "",
                str(baseline_doc["reference_allocator_note"]),
                "",
            ]
        lines += ["## Known failures (explicit baseline)", ""]
        for nodeid, why in sorted(baseline.items()):
            lines.append(f"- `{nodeid}` — {why}")
        lines += ["", "## Fixed baseline entries (baseline can shrink)", ""]
        if fixed:
            for nodeid in fixed:
                lines.append(f"- `{nodeid}`")
        else:
            lines.append("- none in this run")
        Path(args.write_report).write_text("\n".join(lines) + "\n", encoding="utf-8")
    return 1 if new_failures or not python_binding_ok else 0


if __name__ == "__main__":
    raise SystemExit(main())
