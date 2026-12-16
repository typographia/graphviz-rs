"""pytest plugin adapting the upstream Graphviz pytest suite to graphviz-rs.

Loaded with: pytest -p gv_acceptance_plugin
Requires GV_UPSTREAM pointing at the pinned Graphviz source tree.

The plugin keeps upstream tests unmodified:
  * hides tools/Tcl that graphviz-rs does not ship behind shutil.which(), so
    upstream skipif decorators do the skipping;
  * skips gvtest.dot() calls whose output format is not implemented here;
  * skips C-helper compile/run tests (the port exposes no libgvc C ABI).
Failures outside these explicit skips are collected into GV_ACCEPTANCE_RESULT
(JSON) for comparison against baseline.json by run_upstream_tests.py.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

# Output formats implemented by graphviz-rs (Format::parse / renderers).
SUPPORTED_FORMATS = frozenset(
    """
    canon cmap cmapx cmapx_np dot dot_json fig gv imap imap_np ismap json
    json0 pic plain plain-ext pov svg svg_inline svgz tk xdot xdot1.2 xdot1.4
    xdot_json
    """.split()
)

ENGINE_TOOLS = frozenset(
    "dot neato fdp sfdp twopi circo osage patchwork nop nop1 nop2".split()
)

# Upstream Graphviz tools that this port does not implement.  Returning None
# from which() makes upstream's own pytest.mark.skipif(which(name) is None)
# decorators skip them cleanly.  Tcl is blocked deliberately: the Tcl binding
# is not part of this port (future work may implement it on top of rtcl).
BLOCKED_TOOLS = frozenset(
    """
    tclsh gvpr gvmap gvmap.sh gv2gml gml2gv dot2gxl gxl2dot gxl2gv edgepaint
    gvedit ccomps acyclic gvcolor gvgen gvpack mm2gv sccmap tred unflatten gc
    cluster dijkstra prune dot_builtins
    """.split()
)

_STATE: dict[str, dict[str, object]] = {"reports": {}}
_BASELINE: dict[str, str] = {}

# Upstream tests that test non-port artifacts (C plugin binaries, other
# Graphviz command-line tools, shellcheck on upstream scripts).  These are
# explicitly not-applicable rather than behavior failures of graphviz-rs.
_NOT_APPLICABLE_PREFIXES = {
    "tests/test_regression.py::test_2185_2": "gvpr tool not provided",
    "tests/test_regression.py::test_2185_3": "gvpr tool not provided",
    "tests/test_regression.py::test_2185_4": "gvpr tool not provided",
    "tests/test_regression.py::test_2185_5": "gvpr tool not provided",
    "tests/test_regression.py::test_2331": "C plugin ABI/library test (no C ABI in port)",
    "tests/test_regression.py::test_2648": "C plugin ABI/library test (no C ABI in port)",
    "tests/test_regression.py::test_2404": "upstream gvmap.sh shellcheck lint",
    "tests/test_regression.py::test_2857_1": "cluster tool not provided",
    "tests/test_regression.py::test_2857_2": "cluster tool not provided",
    "tests/test_regression.py::test_2857_3": "cluster tool not provided",
    "tests/test_regression.py::test_2857_4": "edgepaint tool not provided",
    "tests/test_tools.py::test_sandbox_basic": "dot_sandbox tool not provided",
    "tests/test_tools.py::test_sandbox_noop": "dot_sandbox tool not provided",
    "tests/test_tools.py::test_sandbox_render": "dot_sandbox tool not provided",
    "tests/test_tools.py::test_sandbox_write": "dot_sandbox tool not provided",
    "tests/test_tools.py::test_sandbox_write_2": "dot_sandbox tool not provided",
}

# REF_NONDET: some C Graphviz outputs depend on glibc malloc/tcache address
# order (fdp derived-node edge ordering; IncVPSC splitBlocks).  Those are not
# port defects and must never become byte oracles -- see README.md and
# docs/specs/2026-10-22-rebuild-stderr-report.md.  If an upstream test compares
# such reference bytes, list its nodeid here with an explicit reason so it is
# skipped rather than fixed/enforced.  The current regression files assert
# functional properties (crashes/warnings/JSON shape), not fdp layout bytes.
_ALLOCATOR_DEPENDENT_PREFIXES: dict[str, str] = {}


def _skip_if_unsupported_command(args: tuple[object, ...]) -> None:
    if not args:
        return
    cmd = os.path.basename(str(args[0]))
    if cmd in BLOCKED_TOOLS:
        pytest.skip(f"{cmd} is not provided by graphviz-rs")
    if cmd not in ENGINE_TOOLS:
        return
    for i, arg in enumerate(args[1:], 1):
        if not isinstance(arg, str):
            continue
        fmt = None
        if arg.startswith("-T") and len(arg) > 2:
            fmt = arg[2:]
        elif arg == "-T" and i + 1 < len(args) and isinstance(args[i + 1], str):
            fmt = args[i + 1]
        if fmt is not None and fmt.split(":", 1)[0] not in SUPPORTED_FORMATS:
            pytest.skip(
                f"output format {fmt!r} is not implemented by graphviz-rs"
            )


def pytest_configure(config) -> None:  # noqa: ARG001 - pytest hook signature
    upstream = os.environ.get("GV_UPSTREAM")
    if not upstream:
        raise pytest.UsageError("GV_UPSTREAM must point at the Graphviz source tree")
    tests_dir = str(Path(upstream) / "tests")
    if tests_dir not in sys.path:
        sys.path.insert(0, tests_dir)

    # Tests sometimes bypass gvtest and drive dot/engines via subprocess
    # directly; apply the same scope filter there so unsupported outputs are
    # explicit skips rather than noisy failures.
    real_subprocess_run = subprocess.run
    real_popen = subprocess.Popen

    def compat_run(args, *pargs, **kwargs):
        if isinstance(args, (list, tuple)) or hasattr(args, "__fspath__"):
            _skip_if_unsupported_command(tuple(args))
        return real_subprocess_run(args, *pargs, **kwargs)

    def compat_popen(args, *pargs, **kwargs):
        if isinstance(args, (list, tuple)) or hasattr(args, "__fspath__"):
            _skip_if_unsupported_command(tuple(args))
        return real_popen(args, *pargs, **kwargs)

    subprocess.run = compat_run
    subprocess.Popen = compat_popen

    real_which = shutil.which

    def compat_which(cmd, *args, **kwargs):
        if os.path.basename(str(cmd)) in BLOCKED_TOOLS:
            return None
        return real_which(cmd, *args, **kwargs)

    shutil.which = compat_which

    import gvtest  # noqa: PLC0415 - imported after sys.path/shim setup

    real_dot = gvtest.dot

    def compat_dot(T, source_file=None, source=None):
        if T.split(":", 1)[0] not in SUPPORTED_FORMATS:
            pytest.skip(f"output format {T!r} is not implemented by graphviz-rs")
        return real_dot(T, source_file=source_file, source=source)

    gvtest.dot = compat_dot

    def skip_c_api(*_args, **_kwargs):
        pytest.skip("C API / libgvc helper compilation is not supported by graphviz-rs")

    gvtest.compile_c = skip_c_api
    if hasattr(gvtest, "run_c"):
        gvtest.run_c = skip_c_api
    if hasattr(gvtest, "gvpr"):
        gvtest.gvpr = lambda *_a, **_k: pytest.skip(
            "gvpr is not provided by graphviz-rs"
        )

    for name in ("run", "run_raw"):
        if not hasattr(gvtest, name):
            continue
        real = getattr(gvtest, name)

        def wrapped(*args, _real=real, **kwargs):
            _skip_if_unsupported_command(args)
            return _real(*args, **kwargs)

        setattr(gvtest, name, wrapped)


def pytest_collection_modifyitems(session, config, items) -> None:  # noqa: ARG001
    baseline_path = os.environ.get("GV_ACCEPTANCE_BASELINE")
    if baseline_path:
        try:
            data = json.loads(Path(baseline_path).read_text(encoding="utf-8"))
            _BASELINE.update(data.get("known_failures", {}))
        except Exception:
            pass
    for item in items:
        why = None
        for prefix, reason in _NOT_APPLICABLE_PREFIXES.items():
            if item.nodeid == prefix or item.nodeid.startswith(prefix + "["):
                why = reason
                break
        if why is None and item.nodeid in _BASELINE:
            why = _BASELINE[item.nodeid]
        if why is None:
            for prefix, reason in _ALLOCATOR_DEPENDENT_PREFIXES.items():
                if item.nodeid == prefix or item.nodeid.startswith(prefix + "["):
                    why = reason
                    break
        if why is not None:
            if item.nodeid in _BASELINE:
                item.add_marker(pytest.mark.xfail(reason=why, strict=False))
            else:
                item.add_marker(pytest.mark.skip(reason=why))


def pytest_runtest_logreport(report) -> None:
    if report.when not in ("setup", "call", "teardown"):
        return
    entry = _STATE["reports"].setdefault(report.nodeid, {})
    if report.failed:
        entry["outcome"] = "failed"
        entry["detail"] = str(report.longrepr)[-1600:]
        return
    if report.when == "setup":
        if report.skipped:
            if hasattr(report, "wasxfail"):
                entry.setdefault("outcome", "xfail")
                entry.setdefault("detail", str(report.wasxfail)[:400])
            else:
                entry.setdefault("outcome", "skipped")
                entry.setdefault("detail", str(report.longrepr)[:400])
        return
    if report.when != "call":
        return
    if report.skipped:
        if hasattr(report, "wasxfail"):
            entry["outcome"] = "xfail"
            entry["detail"] = str(report.wasxfail)[:400]
        else:
            entry["outcome"] = "skipped"
            entry["detail"] = str(report.longrepr)[:400]
    elif report.passed:
        if hasattr(report, "wasxfail"):
            entry["outcome"] = "xpassed"
            entry["detail"] = str(report.wasxfail)[:400]
        else:
            entry["outcome"] = "passed"


def pytest_sessionfinish(session, exitstatus) -> None:  # noqa: ARG001
    out = os.environ.get("GV_ACCEPTANCE_RESULT")
    if not out:
        return
    Path(out).write_text(
        json.dumps(
            {"reports": _STATE["reports"]},
            indent=2,
            sort_keys=True,
        )
        + "\n",
        encoding="utf-8",
    )
