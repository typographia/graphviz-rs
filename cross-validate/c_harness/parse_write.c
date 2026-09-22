/* parse_write.c -- pure "parse -> agwrite" truth harness for libcgraph
 * (Graphviz 16.1.0).
 *
 * Reads one DOT graph from stdin, re-seeds the gvContext() node default
 * (gvc.c: agattr_text(NULL, AGNODE, "label", "\\N") — the proto-graph default
 * agmakedatadict copies into every main graph), then writes the graph back
 * with agwrite. This is the *writer* half of `-Tcanon`: `dot -Tcanon` runs
 * dot's ranking phase first (lib/dotgen/rank.c), which installs root edges
 * into clusters (node_induce -> agsubedge) and evicts nodes from them, so for
 * cluster graphs `dot -Tcanon` differs from this harness by exactly those
 * structure mutations. graphviz-rs' canonical writer (write.rs) models those
 * mutations virtually and must reproduce `dot -Tcanon` — this harness pins
 * the underlying parse->write layer.
 *
 * Build against the reference tree (preferred when present):
 *   cc -O2 -DHAVE_CONFIG_H -I"$REF/include" \
 *      -I"$GV_C/lib/cgraph" -I"$GV_C/lib/cdt" -I"$GV_C/lib/util" \
 *      parse_write.c "$GV_C/lib/cgraph/.libs/libcgraph.a" \
 *      "$GV_C/lib/cdt/.libs/libcdt.a" "$GV_C/lib/util/.libs/libutil_C.a" \
 *      -o parse_write
 * ($GV_C is the 16.1.0 checkout/worktree, e.g. ~/src.svg/graphviz-16.1.0.)
 *
 * Usage: parse_write < graph.gv
 */

#include "cghdr.h"
#include <stdio.h>

int main(void) {
  /* gvContext()'s proto-graph default (lib/gvc/gvc.c:28) */
  agattr_text(NULL, AGNODE, "label", "\\N");
  Agraph_t *g = agread(stdin, NULL);
  if (g == NULL) {
    fprintf(stderr, "parse error\n");
    return 1;
  }
  agwrite(g, stdout);
  return 0;
}
