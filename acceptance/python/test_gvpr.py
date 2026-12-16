#!/usr/bin/env python3
"""Self-test for the pure-Python gvpr compatibility implementation."""
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "gvpr.py"


def run_gvpr(args, stdin=""):
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        input=stdin,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )


def main():
    p = run_gvpr(["BEGIN { printf(\"%d %s %.1f\\n\", 5, \"x\", (float)\"1.5\"); }"])
    assert p.returncode == 0 and p.stdout == "5 x 1.5\n", (p.returncode, p.stdout, p.stderr)

    p = run_gvpr(["BEGIN { print(#ARGV); print(0 in ARGV); }", "-a", "abc"])
    assert p.stdout == "1\n1\n", (p.stdout, p.stderr)

    p = run_gvpr(["BEGIN { string a[int]; int n; n=split(\" a  b \", a); print(n, \":\", a[1], \":\", a[3]); }"])
    assert p.stdout == "5:a:b\n", (p.stdout, p.stderr)

    graph = "digraph { a -> b; a -> b; }\n"
    p = run_gvpr(["-c", "N{label=\"X\";}"], graph)
    assert p.returncode == 0 and "a" in p.stdout and "b" in p.stdout and "X" in p.stdout, p.stderr

    p = run_gvpr(["-c", "N{label=\"X\"}"], graph)  # omitted semicolon before }
    assert p.returncode == 0, p.stderr

    p = run_gvpr(["E{clone($O,$);}"], graph)
    assert p.returncode == 0 and "digraph gvpr_result" in p.stdout, (p.stdout, p.stderr)

    # line-numbered compile diagnostic
    p = run_gvpr(["BEGIN {\n // comment\n 0p0p0\n}\n"])
    assert p.returncode == 1 and "line 3:" in p.stderr, (p.returncode, p.stderr)

    # void misuse is rejected before execution
    p = run_gvpr(["BEGIN { void v; print(v); }"])
    assert p.returncode == 1, (p.returncode, p.stderr)

    # END must reject $F
    p = run_gvpr(["END { print($F); }"])
    assert p.returncode == 1, (p.returncode, p.stderr)

    print("gvpr python compat: OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
