/* qsort_probe.c — the glibc-qsort tie-permutation oracle for
 * graphviz/src/common/glibc_qsort.rs (patchwork.allium ruling 1).
 *
 * The reference dot binary links THIS box's glibc, so its qsort is the tie
 * order patchwork's child sort (patchwork.c:162 LIST_SORT, nodecmp
 * :137-147) produces.  This probe qsorts a `treenode_t *`-style POINTER
 * array (8-byte elements, the direct msort path) with nodecmp's exact
 * semantics over a deterministic battery of sizes and duplicate patterns,
 * printing the resulting permutation; graphviz/tests/patchwork_c.rs
 * bit-compares its Rust transcription against every line.
 *
 * Deterministic: the "random" areas come from a fixed 64-bit LCG, identical
 * to the Rust twin.  Output format, one case per line:
 *
 *   # <n> <pattern>
 *   <orig-index> <orig-index> ... (the sorted array's elements, identified
 *                                  by their original position)
 *
 * Build: cc -O2 qsort_probe.c -o qsort_probe
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* nodecmp (patchwork.c:137-147) verbatim, over keyed doubles. */
typedef struct {
    double area;
    long id;
} cell_t;

static int nodecmp(const void *x, const void *y) {
    const cell_t *const *p0 = x;
    const cell_t *const *p1 = y;
    if ((*p0)->area < (*p1)->area) {
        return 1;
    }
    if ((*p0)->area > (*p1)->area) {
        return -1;
    }
    return 0;
}

/* Fixed LCG shared with the Rust test twin. */
static unsigned long long lcg_state = 0x2545F4914F6CDD1DULL;
static double next_area(void) {
    lcg_state = lcg_state * 6364136223846793005ULL + 1442695040888963407ULL;
    /* Map to a positive double with ~52 bits of mantissa variety; values
     * keep full precision (power-of-two scale) so equality patterns stay
     * exact. */
    unsigned long long mant = (lcg_state >> 12) | (1ULL << 52);
    return (double)mant / (double)(1ULL << 20);
}

static void run_case(size_t n, const char *pattern) {
    cell_t *cells = malloc(n * sizeof(cell_t));
    cell_t **ptrs = malloc(n * sizeof(cell_t *));
    for (size_t i = 0; i < n; i++) {
        double a;
        if (strcmp(pattern, "all-equal") == 0) {
            a = 1000.0; /* the DFLT_SZ * SCALE default (patchwork.c:36-37) */
        } else if (strcmp(pattern, "some-equal") == 0) {
            /* three exact tie groups, interleaved */
            a = (double)(i % 3) * 1000.0;
        } else if (strcmp(pattern, "sorted") == 0) {
            a = (double)(i + 1) * 1000.0;
        } else if (strcmp(pattern, "reverse") == 0) {
            a = (double)(n - i) * 1000.0;
        } else if (strcmp(pattern, "random") == 0) {
            a = next_area();
        } else if (strcmp(pattern, "random-tied") == 0) {
            /* random among four exact groups — ties off the insertion order */
            lcg_state = lcg_state * 6364136223846793005ULL + 1442695040888963407ULL;
            a = (double)((lcg_state >> 33) % 4) * 1000.0;
        } else {
            fprintf(stderr, "unknown pattern %s\n", pattern);
            exit(2);
        }
        cells[i].area = a;
        cells[i].id = (long)i;
        ptrs[i] = &cells[i];
    }
    /* LIST_SORT (list.c:355-365) = gv_list_sort_ = qsort over the array. */
    qsort(ptrs, n, sizeof(cell_t *), nodecmp);
    printf("# %llu %s\n", (unsigned long long)n, pattern);
    for (size_t i = 0; i < n; i++) {
        printf("%ld%c", ptrs[i]->id, i + 1 == n ? '\n' : ' ');
    }
    free(ptrs);
    free(cells);
}

int main(void) {
    static const char *pats[] = {"all-equal",   "some-equal", "sorted",
                                 "reverse",     "random",     "random-tied"};
    /* Every size 1..64 (the insertion/small-run mainline) ... */
    for (size_t n = 1; n <= 64; n++) {
        for (size_t p = 0; p < sizeof(pats) / sizeof(pats[0]); p++) {
            lcg_state = 0x2545F4914F6CDD1DULL; /* per-case reset: the Rust
                                                  twin regenerates exactly */
            run_case(n, pats[p]);
        }
    }
    /* ... and the larger sizes around the buffer/dispatch thresholds:
     * 8*128 = 1024 (the stack-buffer boundary) and beyond it. */
    static const size_t big[] = {65,   100, 127, 128, 129, 130,  191,
                                 255,  256, 257, 341, 511, 512,  513,
                                 1000, 1024, 2048, 5000};
    for (size_t b = 0; b < sizeof(big) / sizeof(big[0]); b++) {
        for (size_t p = 0; p < sizeof(pats) / sizeof(pats[0]); p++) {
            lcg_state = 0x2545F4914F6CDD1DULL;
            run_case(big[b], pats[p]);
        }
    }
    return 0;
}
