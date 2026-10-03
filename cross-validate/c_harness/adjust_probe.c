/* adjust_probe -- the C ground-truth oracle for graphviz-rs' adjust family
 * (lib/neatogen/adjust.c + the Fortune voronoi stack + poly.c +
 * constraint.c's scAdjust).  Links the REFERENCE BUILD's OWN .o objects, so
 * the Rust transcription is bit-compared against the exact code the
 * reference binary runs.
 *
 * Input: a graph on stdin whose nodes carry `pos="x,y"` (INCHES — the
 * adjust family's ND_pos convention; the caller does the PSinputscale
 * division), `width`/`height` and any overlap/normalize/scale/sep
 * attributes.  The probe performs the minimal node init the pass needs
 * (ND_pos alloc + the width/height parse — the slice of common_init_node
 * adjust reads), runs adjustNodes(g) and prints one
 * `<name> <%.17g x> <%.17g y>` line per node.
 *
 * Build (graphviz/tests/adjust_c.rs does this on the fly):
 *   GV_C=<graphviz 16.1.0 source tree> REF_LIB=<ref-root/lib>
 *   cc -O2 -I$GV_C/lib -I$GV_C/lib/common -I$GV_C/lib/cgraph \
 *      -I$GV_C/lib/gvc -I$REF_LIB/include/graphviz \
 *      adjust_probe.c adjust_probe_shims.c adjust_probe_shims2.c \
 *      $GV_C/lib/neatogen/{adjust,geometry,site,heap,hedges,poly,edges,
 *                          info,constraint}.o
 *      $GV_C/lib/common/libcommon_C_la-{utils,pointset,globals,geom}.o
 *      $GV_C/lib/sparse/{SparseMatrix,general}.o
 *      -o adjust_probe -L$REF_LIB -lcgraph -lcdt -lm
 * The shims stub the symbols the linked objects pull from worlds the pass
 * does not exercise (bind_shape/make_label/free_label/arrow_bb from the
 * shape stack, removeoverlaps from the GTS world, dotgen's rank() behind
 * constraint.c's constraint-graph solve, and a shapeOf pinned to SH_POINT —
 * the probe's ellipse nodes take genRound's circle path either way).
 * Regenerables: the outputs are not committed; the oracle-required test
 * panics when the compiler or the reference tree is absent (RULEBOOK 7.6).
 */
#include <cgraph/cgraph.h>
#include <common/types.h>
#include <util/alloc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern int adjustNodes(Agraph_t * G);

static double rd(Agnode_t *n, const char *name, double dflt) {
  Agsym_t *s = agfindnodeattr(agraphof(n), name);
  if (!s) return dflt;
  const char *v = agxget(n, s);
  if (!*v) return dflt;
  return strtod(v, NULL);
}

int main(void) {
  Agraph_t *g = agread(stdin, NULL);
  if (!g) return 2;
  for (Agnode_t *n = agfstnode(g); n; n = agnxtnode(g, n)) {
    /* mirror common_init_node's first act (utils.c:428): the zero-filled
     * node record — without it ND_clust is uninitialized stack noise and
     * makePoly/makeAddPoly take different arms per statement order */
    agbindrec(n, "Agnodeinfo_t", sizeof(Agnodeinfo_t), true);
    ND_pos(n) = gv_calloc(2, sizeof(double));
    const char *pos = "";
    Agsym_t *s = agfindnodeattr(g, "pos");
    if (s) pos = agxget(n, s);
    if (*pos) {
      sscanf(pos, "%lf,%lf", ND_pos(n), ND_pos(n) + 1);
    }
    ND_width(n) = rd(n, "width", 0.75);
    ND_height(n) = rd(n, "height", 0.5);
  }
  adjustNodes(g);
  for (Agnode_t *n = agfstnode(g); n; n = agnxtnode(g, n)) {
    double *p = ND_pos(n);
    printf("%s %.17g %.17g\n", agnameof(n), p[0], p[1]);
  }
  return 0;
}
