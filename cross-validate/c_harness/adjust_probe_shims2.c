#include <cgraph/cgraph.h>
#include <common/types.h>
/* shapeOf shim: the probe's nodes are ellipses, whose real shapeOf is
 * SH_POLY with sides<3+regular (makePoly resolves that to CIRCLE +
 * genRound) — SH_POINT takes the same genRound path with the same kind */
#define SH_POINT 3
int shapeOf(Agnode_t *n) { (void)n; return SH_POINT; }
void bind_shape(Agraph_t *g, Agnode_t *n) { (void)g; (void)n; }
void make_label(void) {}
void free_label(void) {}
void arrow_bb(void) {}
void removeoverlaps(void) {}
