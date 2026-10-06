#!/usr/bin/env bash
# Build + run the W5 STEP-0 DegType probe (see degtype_probe.c header).
# Links the reference build's own objects; the f64 twin of stress.c is
# compiled from the same source with the DegType line made conditional and
# the six global symbols renamed.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
GV_C="${GV_C:-$HOME/src.svg/graphviz-16.1.0}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

INC="-I$GV_C/lib -I$GV_C/lib/common -I$GV_C/lib/cgraph -I$GV_C/lib/gvc -I$GV_C/lib/neatogen -I$GV_C/lib/util -I$GV_C/lib/pathplan -I$GV_C/lib/cdt -I$GV_C"

# -- the twin: same source, DegType conditional, symbols renamed --
sed -e 's|^#define DegType long double|#ifdef DEGTYPE_F64_TWIN\n#define DegType double\n#else\n#define DegType long double\n#endif|' \
    "$GV_C/lib/neatogen/stress.c" > "$WORK/stress_f64.c"
grep -q 'DEGTYPE_F64_TWIN' "$WORK/stress_f64.c"  # the sed must have fired

REN="-Dstress_majorization_kD_mkernel=mkernel_f64 \
-Dcompute_apsp_packed=apsp_packed_f64 \
-Dcompute_apsp_artificial_weights_packed=apsp_art_f64 \
-DcircuitModel=circuitModel_f64 \
-DmdsModel=mdsModel_f64 \
-DinitLayout=initLayout_f64"

cc -O2 -fno-fast-math $INC -DDEGTYPE_F64_TWIN $REN \
   "$WORK/stress_f64.c" -c -o "$WORK/stress_f64.o"

REF_OBJS="$GV_C/lib/neatogen/stress.o $GV_C/lib/neatogen/matrix_ops.o \
$GV_C/lib/neatogen/conjgrad.o $GV_C/lib/neatogen/bfs.o \
$GV_C/lib/neatogen/dijkstra.o $GV_C/lib/neatogen/kkutils.o \
$GV_C/lib/neatogen/pca.o $GV_C/lib/neatogen/closest.o \
$GV_C/lib/neatogen/embed_graph.o $GV_C/lib/neatogen/circuit.o \
$GV_C/lib/neatogen/lu.o $GV_C/lib/neatogen/matinv.o \
$GV_C/lib/common/libcommon_C_la-globals.o $GV_C/lib/common/libcommon_C_la-utils.o"

REF_LIB="${GV_C_REF_LIB:-$(readlink -f "$HERE/../ref-root")/lib}"

# new_array/free_array live in stuff.o; the shape-stack symbols utils.o
# pulls are the adjust_probe shims (the probe drives none of those paths)
SELFFLAG=""
[ "${SELF_TEST:-0}" = "1" ] && SELFFLAG="-DSELF_TEST"
cc -O2 $SELFFLAG $INC "$HERE/degtype_probe.c" "$WORK/stress_f64.o" $REF_OBJS \
   "$HERE/degtype_probe_shims.c" \
   "$HERE/adjust_probe_shims.c" "$HERE/adjust_probe_shims2.c" \
   -L"$REF_LIB" -lcgraph -lcdt -lm -o "$WORK/degtype_probe"

"$WORK/degtype_probe"
