/* degtype_probe shims: the symbols the linked reference objects pull that the
 * probe never exercises (the adjust_probe shims cover the shape stack; these
 * cover stuff.o/timing/emit leftovers).  new_array/free_array ARE executed
 * (circuitModel allocates Gm/Gm_inv through them) and are transcribed from
 * stuff.c:39-60 verbatim; the rest sit only on Verbose=0 / unreachable paths.
 */
#include <stddef.h>
#include <stdlib.h>

/* stuff.c:39-52 */
double **new_array(int m, int n, double ival) {
    double **rv = calloc((size_t)m, sizeof(double *));
    double *mem = calloc((size_t)m * (size_t)n, sizeof(double));
    for (int i = 0; i < m; i++) {
        rv[i] = mem;
        mem += n;
        for (int j = 0; j < n; j++) rv[i][j] = ival;
    }
    return rv;
}

/* stuff.c:54-60 */
void free_array(double **rv) {
    if (rv) {
        free(rv[0]);
        free(rv);
    }
}

/* timing.c -- Verbose-gated callers only (the probe runs Verbose = 0) */
static double fake_clock;
void start_timer(void) { fake_clock = 0.0; }
double elapsed_sec(void) { return fake_clock; }

/* the emit-side overlap helper utils.o's overlap_bezier pulls; unreachable
 * from the probe's call surface */
void lineToBox(void) {}
