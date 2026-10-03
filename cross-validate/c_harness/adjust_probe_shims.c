#include <common/types.h>
/* constraint.c's constraint-graph solve pulls dotgen's rank(); the probe
 * never drives overlap=ortho* (cAdjust), so the stub is unreachable */
int rank(graph_t *g, int balance, int maxiter) { (void)g; (void)balance; (void)maxiter; return 0; }
