# Reference goldens

100 normalized layout JSON files, one per fixture in `../fixtures/`, generated
by the pinned reference oracles:

- d2 (TALA/d2grid/d2sequence2/d2ports/d2near): git commit
  `3c8f51c680eb46ef77df3c001bdef6d8070c4fb7`, via the Go harness in
  `../go/d2-harness` (build with `../scripts/build_d2_harness.sh`).
- ELK: `elkjs@0.12.0` (`../scripts/elk_oracle.js`).
- dagre: `@dagrejs/dagre@3.1.1` + `@dagrejs/graphlib@4.0.5`
  (`../scripts/dagre_oracle.js`).

Regenerate with `../scripts/generate_goldens.py` (see `../README.md` for
commands, pinned paths/hashes, and the `D2_REF`/`ELK_BUNDLED`/`DAGRE_MODULE`
environment variables).  Goldens are checked in so the CI gate
(`judge/gates/layout-oracle.sh`) runs without network, Node, or Go.
