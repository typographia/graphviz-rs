# margin-fix brief — graph-level `margin` render attribute

Date: 2026-10-05. Dispatcher: controller. Branch: `margin-fix` worktree off
master (HEAD at dispatch). Implementer: sonnet. Small wave: one render-layer
gap on ALREADY-LANDED surface. Handback feeds a controller-inline review
(small scope) + the standard gate re-run.

## Discovery (controller-verified on master, probe read verbatim)

W3's B3 sweep surfaced it; controller reproduced before dispatch:

    $ printf 'digraph{margin=0.5; a->b;}' | dot -Tsvg
    ref:  width="134pt" height="188pt" viewBox="36.00 36.00 98.00 152.00"
          ... translate(40 148)
    port: width="62pt" height="116pt" viewBox="0.00 0.00 62.00 116.00"
          ... translate(4 112)

-Tcanon on the same input is IDENTICAL (margin is render-only; the attr
still round-trips through canon as a normal graph attribute). The port
ignores `margin`; C expands the canvas by the margin on every side.

## Governing C anchors (ground truth — read them, don't trust this summary)

- `lib/common/emit.c:3229-3320` — init_graph_margin / init_job_margin:
  the `margin` graph attr ("x" or "x,y", INCH), the default when absent,
  the POINTS conversion, any clamp/round, and how job->margin feeds
  width/height/viewBox/translate/canvasBox.
- Determine the FULL consumer set of job->margin across the formats the
  port has LANDED (svg is proven above; check dot/gv/plain/canon in the C
  and in the port's emit paths). Mirror exactly what C does per landed
  format; implement nothing for formats the port doesn't have.
- Corner cases to transcribe (each gets a pin if C-distinct): margin="0,0"
  (and margin=0), absent (the default — port must stay byte-identical to
  today's goldens), "0.5,1" per-axis, negative margins if C accepts them,
  margin on a graph with clusters, margin interacting with `size`/`ratio`
  if init_job_margin orders it that way in C.

## Gates (all in your worktree; controller re-runs on merge)

1. New pins vs the LIVE reference (rc+stdout+stderr byte parity), at
   minimum the probe set above × -Tsvg; every pin carries a real ref leg.
2. Full suite + clippy --workspace --all-targets -D warnings = 0; the four
   profile legs you touch stay green (corpus has no margin= files — today's
   goldens must not move).
3. `M2_ENGINES=dot bash ./sweep_formats.sh dot` from cross-validate/ (via
   bash; no exec bit) stays at its current all-green state.
4. `bash ./ci.sh` walks through.

## Standing constraints (non-negotiable)

- NEVER run `perf_harness.sh` or touch `BASELINE.*` — controller-only.
- No commits to master; commit to your worktree branch only.
- ε=0 byte law; §1 zero-dep/no-unsafe/no-threads; probe output read
  verbatim or not at all; diagnostics byte-for-byte.
- NEVER run the default golden path; goldens are shared with parallel
  waves (M2_ENGINES=<E> only, and only if a gate legitimately needs a new
  engine group — margin-fix should need NO new goldens).

## Handback format

Per the W2 pattern: every disposition, gate evidence with real numbers, a
pin-fails-on-BASE transcript (BASE = master at dispatch — margin pins must
fail there), the deferred list, the commit list.
