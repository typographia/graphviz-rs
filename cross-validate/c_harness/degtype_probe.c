/* degtype_probe -- the W5 STEP-0 measure-then-decide instrument (neato.allium
 * open question 1 / controller RULING 1, FloatCoreRule).  Links the REFERENCE
 * BUILD'S OWN stress.o + matrix_ops.o + conjgrad.o + bfs.o + dijkstra.o +
 * kkutils.o + pca.o + closest.o + embed_graph.o + circuit.o + lu.o +
 * matinv.o, and measures whether f64 accumulation of the Laplacian degree
 * diagonal EVER changes the float-rounded result, on a battery.
 *
 * The two DegType sites (stress.c:779 `#define DegType long double`):
 *   site 1  the setup diagonal         stress.c:943-957
 *   site 2  the per-iteration rebuild  stress.c:986-1032
 * Both accumulate FLOAT values (val is float) into the accumulator before a
 * store back to float.  The probe runs both accumulations -- DegType as
 * written (long double) and with `double` -- over the SAME reference-produced
 * data, and bit-compares every float store.
 *
 * Three legs:
 *   A  site 1 (setup) over the reference's own Dij matrices, produced by
 *      compute_apsp_packed / circuitModel / mdsModel /
 *      compute_apsp_artificial_weights_packed from stress.o (and
 *      dijkstra_f's driver loop for the weighted-shortpath matrix, the
 *      :645-661 eight lines around the reference's own dijkstra_f --
 *      compute_weighted_apsp_packed is static, its body is this loop) on
 *      battery graphs: every model the dense path can take.
 *   B  site 2 (rebuild) over real lap2 + real float coords: the coords come
 *      from the reference's own stress_majorization_kD_mkernel runs (final
 *      d_coords, cast exactly as stress.c:916-923 does) AND from fresh
 *      drand48 layouts centered by the reference's own orthog1 -- the same
 *      distribution initLayout feeds.  Each rebuild runs the C loop verbatim
 *      (square_vec/invert_vec/invert_sqrt_vec/set_vector_valf/sqrt_vecf come
 *      from matrix_ops.o, so every step is the reference's own code except
 *      the accumulator width).
 *   C  end-to-end: a twin of stress.c compiled from the same source with
 *      `#define DegType double` and the six global symbols renamed (see
 *      degtype_probe.sh), run against the reference stress.o over the whole
 *      battery; final d_coords are bit-compared.  This is the port's actual
 *      contract (the Rust transcription carries f64 exactly where the twin
 *      does).
 *
 * Verdict output (read verbatim or not at all -- the W2 lesson):
 *   SITE1   cases=<n> diffs=<n>   (float stores differing)
 *   SITE2   cases=<n> diffs=<n>
 *   F64EXACT cells=<n> maybe-inexact=<n> maxspread=<bits>  (why: exactness of
 *      f64 -- a cell is "maybe-inexact" when the summand exponent spread + 24
 *      significand bits exceeds f64's 53, i.e. where f64 rounding was even
 *      possible)
 *   E2E     cases=<n> bytewise-diffs=<n>
 *   DIFF <leg> model=<m> case=<c> row=<i> cell=<k> f80=<hex> f64=<hex>
 * Any DIFF line means "ever" -> the software-f80 escalation fires.
 *
 * Regenerables: outputs are not committed.
 */
#include <cgraph/cgraph.h>
#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <neatogen/neato.h>
#include <neatogen/stress.h>
#include <neatogen/matrix_ops.h>
#include <neatogen/conjgrad.h>
#include <neatogen/kkutils.h>
#include <neatogen/dijkstra.h>

/* stress.c:777-779 -- DegType is a .c-local #define, not a header symbol;
 * the reference-width legs spell it exactly as the C does */
#define DegType long double

/* the twin's entry (stress_f64.o); everything else binds to the reference */
int mkernel_f64(vtx_data *graph, int n, double **d_coords, node_t **nodes,
                int dim, int opts, int model, int maxi);

/* ------------------------------------------------------------------ */
/* deterministic battery RNG (independent of the streams under test)   */
static uint64_t st;
static void bseed(uint64_t s) { st = s; }
static uint32_t nxt(void) {
    st = st * 6364136223846793005ULL + 1442695040888963407ULL;
    return (uint32_t)(st >> 33);
}
static int rni(int lo, int hi) { return lo + (int)(nxt() % (uint32_t)(hi - lo + 1)); }

/* ------------------------------------------------------------------ */
/* battery graph construction (vtx_data shape per sparsegraph.h:26-33) */
typedef struct {
    int n;
    vtx_data *g;      /* heap; rows own edges/ewgts arrays */
    int have_wt;
    float **gen_ewgts; /* the generator's ewgts rows (a model pass may swap
                        * the row pointers; see free_bgraph) */
    Agraph_t *cg;     /* the cgraph twin (nodes carry ND_pos/ND_pinned) */
    node_t **nodes;   /* creation order */
} BGraph;

/* edge lengths drawn from a SMALL value set so ties and equal-distance
 * corners are common (the interesting cells for rounding) */
static const float lens[] = { 1.0f, 1.0f, 1.0f, 2.0f, 3.0f, 0.5f, 7.0f, 0.25f, 100.0f };
#define NLENS ((int)(sizeof(lens) / sizeof(lens[0])))

static void free_bgraph(BGraph *b) {
    if (b->g) {
        for (int i = 0; i < b->n; i++) {
            free(b->g[i].edges);
        }
        /* the ewgts rows were ONE block (see gen_bgraph); the MODEL_SUBSET
         * no-weights arm leaves rows 1.. pointing into its own freed scratch
         * (stress.c:747-766) -- either way only the generator's block goes */
        free(b->gen_ewgts ? b->gen_ewgts[0] : NULL);
        free(b->gen_ewgts);
        free(b->g);
        b->g = NULL;
    }
    if (b->cg) {
        agclose(b->cg);
        b->cg = NULL;
    }
    free(b->nodes);
    b->nodes = NULL;
}

/* the real-cgraph twin: n nodes with zero-filled records (ND_pinned = 0, so
 * hasPos/isFixed are false and initLayout draws drand48 per axis), Ndim
 * ND_pos doubles each */
static void gen_cgraph(BGraph *b, int n) {
    b->cg = agopen("probe", Agundirected, NULL);
    b->nodes = calloc((size_t)n, sizeof(node_t *));
    agbindrec(b->cg, "Agraphinfo_t", sizeof(Agraphinfo_t), true);
    for (int i = 0; i < n; i++) {
        char name[32];
        snprintf(name, sizeof(name), "n%d", i);
        node_t *np = agnode(b->cg, name, 1);
        agbindrec(np, "Agnodeinfo_t", sizeof(Agnodeinfo_t), true);
        ND_pos(np) = calloc(3, sizeof(double));
        ND_pinned(np) = 0;
        b->nodes[i] = np;
    }
}

/* undirected random graph with self loops at edges[0]; ewgts optionally
 * present (row[0] undefined, exactly as makeGraphData leaves it) */
static void gen_bgraph(BGraph *b, int n, int approx_deg, int weighted) {
    b->n = n;
    b->have_wt = weighted;
    b->g = calloc((size_t)n, sizeof(vtx_data));
    gen_cgraph(b, n);
    int cap = n * (approx_deg + 2) + 4;
    int *adj = calloc((size_t)n * (size_t)cap, sizeof(int));
    int *deg = calloc((size_t)n, sizeof(int));
    int target = n * approx_deg;
    for (int e = 0; e < target; e++) {
        int i = rni(0, n - 1), j = rni(0, n - 1);
        if (i == j) continue;
        adj[(size_t)i * cap + deg[i]++] = j;
        adj[(size_t)j * cap + deg[j]++] = i;
    }
    float *wgt = calloc((size_t)n * (size_t)cap, sizeof(float));
    for (int i = 0; i < n; i++)
        for (int k = 0; k < deg[i]; k++)
            wgt[(size_t)i * cap + k] = lens[nxt() % NLENS];
    /* dedup while filling so the ewgts block is strided EXACTLY by each
     * row's final nedges -- restore_old_weights (kkutils.c:196-207) and
     * compute_apsp_artificial_weights_packed's restore walk
     * `old_weights += graph[i].nedges`, so makeGraphData's tightly packed
     * single block is the only shape the reference code supports */
    float *ewgts_block = weighted ? calloc((size_t)(n * (cap + 1)), sizeof(float)) : NULL;
    if (weighted) b->gen_ewgts = calloc(1, sizeof(float *));
    float *w = ewgts_block;
    for (int i = 0; i < n; i++) {
        vtx_data *row = &b->g[i];
        row->edges = calloc((size_t)(deg[i] + 1), sizeof(int));
        row->edges[0] = i;
        int m = 1;
        for (int k = 0; k < deg[i]; k++) {
            int j = adj[(size_t)i * cap + k];
            int dup = 0;
            for (int t = 1; t < m; t++)
                if (row->edges[t] == j) { dup = 1; break; }
            if (dup) continue;
            row->edges[m] = j;
            m++;
        }
        row->nedges = m;
        if (weighted) {
            row->ewgts = w;
            w += m;
            /* each kept neighbor takes its FIRST raw-adjacency length */
            for (int k = 1; k < m; k++) {
                int j = row->edges[k], pos = -1;
                for (int q = 0; q < deg[i] && pos < 0; q++)
                    if (adj[(size_t)i * cap + q] == j) pos = q;
                row->ewgts[k] = wgt[(size_t)i * cap + pos];
            }
        }
    }
    if (weighted) b->gen_ewgts[0] = ewgts_block;
    free(adj); free(deg); free(wgt);
}

/* new_array twin (stuff.c:39-52) */
static double **new_arr(int m, int n, double ival) {
    double **rv = calloc((size_t)m, sizeof(double *));
    double *mem = calloc((size_t)m * (size_t)n, sizeof(double));
    for (int i = 0; i < m; i++) {
        rv[i] = mem;
        mem += n;
        for (int j = 0; j < n; j++) rv[i][j] = ival;
    }
    return rv;
}

static void free_arr(double **a) {
    if (a) { free(a[0]); free(a); }
}

/* ------------------------------------------------------------------ */
static long site1_cases, site1_diffs;
static long site2_cases, site2_diffs;
static long cells_total, cells_maybe_inexact;
static int  max_spread_bits = -1;
static long e2e_cases, e2e_diffs;

static void report_diff(const char *tag, int model, int cs, int row, int cell,
                        unsigned a, unsigned b) {
    fprintf(stderr, "DIFF %s model=%d case=%d row=%d cell=%d f80=%08x f64=%08x\n",
            tag, model, cs, row, cell, a, b);
}

/* exactness audit: the exponent spread (base-2 exponents of the float
 * summands) decides whether an f64 accumulation of 24-bit-mantissa floats
 * could round at all (spread + 24 > 53). */
static void audit_spread(const float *vals, int n) {
    int mn = 100000, mx = -100000;
    int any = 0;
    for (int i = 0; i < n; i++) {
        float v = vals[i];
        if (v == 0.0f) continue;
        int e;
        frexpf(v, &e);
        if (e < mn) mn = e;
        if (e > mx) mx = e;
        any = 1;
    }
    if (!any) return;
    int spread = mx - mn;
    if (spread > max_spread_bits) max_spread_bits = spread;
    cells_total++;
    if (spread + 24 > 53) cells_maybe_inexact++;
}

/* SITE 1 -- stress.c:941-957 verbatim, twice, over one lap2. */
static void site1(const float *lap2_ref, int n, int model, int cs) {
    int laplen = n * (n + 1) / 2;
    float *lap2 = malloc(sizeof(float) * (size_t)laplen);
    float *lap2d = malloc(sizeof(float) * (size_t)laplen);
    memcpy(lap2, lap2_ref, sizeof(float) * (size_t)laplen);
    memcpy(lap2d, lap2_ref, sizeof(float) * (size_t)laplen);

    /* reference width */
    {
        int count = 0;
        DegType *degrees = calloc((size_t)n, sizeof(DegType));
        for (int i = 0; i < n - 1; i++) {
            DegType degree = 0;
            count++;
            for (int j = 1; j < n - i; j++, count++) {
                float val = lap2[count];
                degree += val;
                degrees[i + j] -= val;
            }
            degrees[i] -= degree;
        }
        for (int step = n, count2 = 0, i = 0; i < n; i++, count2 += step, step--)
            lap2[count2] = (float)degrees[i];
        free(degrees);
    }
    /* f64 width */
    {
        int count = 0;
        double *degrees = calloc((size_t)n, sizeof(double));
        for (int i = 0; i < n - 1; i++) {
            double degree = 0;
            count++;
            for (int j = 1; j < n - i; j++, count++) {
                float val = lap2d[count];
                degree += (double)val;
                degrees[i + j] -= (double)val;
            }
            degrees[i] -= degree;
        }
        for (int step = n, count2 = 0, i = 0; i < n; i++, count2 += step, step--)
            lap2d[count2] = (float)degrees[i];
        free(degrees);
    }

    site1_cases++;
    for (int step = n, count2 = 0, i = 0; i < n; i++, count2 += step, step--) {
        if (step > 1) audit_spread(&lap2_ref[count2 + 1], step - 1);
        if (lap2[count2] != lap2d[count2]) {
            site1_diffs++;
            unsigned a, b;
            memcpy(&a, &lap2[count2], 4);
            memcpy(&b, &lap2d[count2], 4);
            report_diff("SITE1", model, cs, i, count2, a, b);
        }
    }
    free(lap2);
    free(lap2d);
}

/* SITE 2 -- stress.c:981-1032 verbatim, twice, over one lap2 + coords.
 * acc_is_f64 selects the accumulator: 0 = long double (reference), 1 = f64. */
static void rebuild(float *lap2, float *lap1, float *dist_accumulator,
                    void *degrees_v, int acc_is_f64, float **coords, int n,
                    int dim, int exp) {
    if (!acc_is_f64) {
        DegType *degrees = (DegType *)degrees_v;
        memset(degrees, 0, (size_t)n * sizeof(DegType));
        if (exp == 2) sqrt_vecf(n * (n + 1) / 2, lap2, lap1);
        for (int count = 0, i = 0; i < n - 1; i++) {
            int len = n - i - 1;
            set_vector_valf(len, 0, dist_accumulator);
            for (int k = 0; k < dim; k++) {
                for (int x = 0; x < len; ++x) {
                    float tmp = coords[k][i] + -1.0f * (coords[k] + i + 1)[x];
                    dist_accumulator[x] += tmp * tmp;
                }
            }
            invert_sqrt_vec(len, dist_accumulator);
            for (int j = 0; j < len; j++) {
                if (dist_accumulator[j] >= FLT_MAX || dist_accumulator[j] < 0)
                    dist_accumulator[j] = 0;
            }
            count++;
            DegType degree = 0;
            if (exp == 2) {
                for (int j = 0; j < len; j++, count++) {
                    float val = lap1[count] *= dist_accumulator[j];
                    degree += val;
                    degrees[i + j + 1] -= val;
                }
            } else {
                for (int j = 0; j < len; j++, count++) {
                    float val = lap1[count] = dist_accumulator[j];
                    degree += val;
                    degrees[i + j + 1] -= val;
                }
            }
            degrees[i] -= degree;
        }
        for (int step = n, count = 0, i = 0; i < n; i++, count += step, step--)
            lap1[count] = (float)degrees[i];
    } else {
        double *degrees = (double *)degrees_v;
        memset(degrees, 0, (size_t)n * sizeof(double));
        if (exp == 2) sqrt_vecf(n * (n + 1) / 2, lap2, lap1);
        for (int count = 0, i = 0; i < n - 1; i++) {
            int len = n - i - 1;
            set_vector_valf(len, 0, dist_accumulator);
            for (int k = 0; k < dim; k++) {
                for (int x = 0; x < len; ++x) {
                    float tmp = coords[k][i] + -1.0f * (coords[k] + i + 1)[x];
                    dist_accumulator[x] += tmp * tmp;
                }
            }
            invert_sqrt_vec(len, dist_accumulator);
            for (int j = 0; j < len; j++) {
                if (dist_accumulator[j] >= FLT_MAX || dist_accumulator[j] < 0)
                    dist_accumulator[j] = 0;
            }
            count++;
            double degree = 0;
            if (exp == 2) {
                for (int j = 0; j < len; j++, count++) {
                    float val = lap1[count] *= dist_accumulator[j];
                    degree += (double)val;
                    degrees[i + j + 1] -= (double)val;
                }
            } else {
                for (int j = 0; j < len; j++, count++) {
                    float val = lap1[count] = dist_accumulator[j];
                    degree += (double)val;
                    degrees[i + j + 1] -= (double)val;
                }
            }
            degrees[i] -= degree;
        }
        for (int step = n, count = 0, i = 0; i < n; i++, count += step, step--)
            lap1[count] = (float)degrees[i];
    }
}

static void site2(const float *lap2_ref, float **coords, int n, int dim, int exp,
                  int model, int cs) {
    int laplen = n * (n + 1) / 2;
    float *lap2 = malloc(sizeof(float) * (size_t)laplen);
    float *lap2d = malloc(sizeof(float) * (size_t)laplen);
    float *lap1 = calloc((size_t)laplen, sizeof(float));
    float *lap1d = calloc((size_t)laplen, sizeof(float));
    float *da = calloc((size_t)n, sizeof(float));
    float *dad = calloc((size_t)n, sizeof(float));
    DegType *degrees = calloc((size_t)n, sizeof(DegType));
    double *degreesd = calloc((size_t)n, sizeof(double));
    memcpy(lap2, lap2_ref, sizeof(float) * (size_t)laplen);
    memcpy(lap2d, lap2_ref, sizeof(float) * (size_t)laplen);

    rebuild(lap2, lap1, da, degrees, 0, coords, n, dim, exp);
    rebuild(lap2d, lap1d, dad, degreesd, 1, coords, n, dim, exp);

    site2_cases++;
    for (int step = n, count = 0, i = 0; i < n; i++, count += step, step--) {
        if (lap1[count] != lap1d[count]) {
            site2_diffs++;
            unsigned a, b;
            memcpy(&a, &lap1[count], 4);
            memcpy(&b, &lap1d[count], 4);
            report_diff("SITE2", model, cs, i, count, a, b);
        }
    }
    /* row 0's off-diagonal entries -- the audited summands of the widest
     * cells, for the why-record */
    if (n > 1) audit_spread(&lap2_ref[1], n - 1);

    free(lap2); free(lap2d); free(lap1); free(lap1d);
    free(da); free(dad); free(degrees); free(degreesd);
}

/* ------------------------------------------------------------------ */
/* compute_weighted_apsp_packed (stress.c:645-661) around the reference's own
 * dijkstra_f -- the function is static in stress.o, the loop is its whole
 * body */
static float *weighted_apsp(vtx_data *graph, int n) {
    float *Dij = calloc((size_t)(n * (n + 1) / 2), sizeof(float));
    float *Di = calloc((size_t)n, sizeof(float));
    int count = 0;
    for (int i = 0; i < n; i++) {
        dijkstra_f(i, graph, n, Di);
        for (int j = i; j < n; j++) Dij[count++] = Di[j];
    }
    free(Di);
    return Dij;
}

/* the model tables the dense path takes (stress.c:833-859) */
static float *dij_for(vtx_data *graph, int n, int model) {
    float *dij = NULL;
    switch (model) {
    case MODEL_CIRCUIT:
        dij = circuitModel(graph, n);
        if (!dij) break; /* the :841-846 revert */
        return dij;
    case MODEL_MDS:
        dij = mdsModel(graph, n);
        if (!dij) break; /* mdsModel returns 0 without ewgts (:672-673) */
        return dij;
    case MODEL_SUBSET:
        return compute_apsp_artificial_weights_packed(graph, n);
    default:
        break;
    }
    if (graph->ewgts) return weighted_apsp(graph, n);
    return compute_apsp_packed(graph, n);
}

int main(void) {
    Verbose = 0;
    Epsilon = 0.0; /* never converge: the dense loop runs to maxi, maximal
                      accumulation exercise */

    static const int ns[] = { 2, 3, 4, 5, 8, 13, 21, 34, 55, 89, 144 };
    static const int degs[] = { 1, 2, 3, 5 };
    int cs = 0;

    /* ---- Legs A + B ---- */
    for (size_t nidx = 0; nidx < sizeof(ns) / sizeof(ns[0]); nidx++) {
        for (size_t didx = 0; didx < sizeof(degs) / sizeof(degs[0]); didx++) {
            for (int weighted = 0; weighted < 2; weighted++) {
                for (int model = 0; model <= 3; model++) {
                    int n = ns[nidx];
                    BGraph b;
                    memset(&b, 0, sizeof(b));
                    bseed(0x9E3779B97F4A7C15ULL ^
                          ((uint64_t)n * 131 + (uint64_t)degs[didx] * 17 +
                           (uint64_t)weighted * 5 + (uint64_t)model));
                    gen_bgraph(&b, n, degs[didx], weighted);
                    float *dij = dij_for(b.g, n, model);

                    /* Leg A: the setup diagonal, both exp shapes */
                    for (int exp = 1; exp <= 2; exp++) {
                        int laplen = n * (n + 1) / 2;
                        float *lap2 = malloc(sizeof(float) * (size_t)laplen);
                        memcpy(lap2, dij, sizeof(float) * (size_t)laplen);
                        if (exp == 2) square_vec(laplen, lap2);
                        invert_vec(laplen, lap2);
                        site1(lap2, n, model, cs);
                        free(lap2);
                    }

                    /* Leg B: coords from the reference's own mkernel run
                     * (trial 2) and from fresh drand48/orthog1 layouts
                     * (trials 0/1 -- the initLayout distribution) */
                    double **coords = new_arr(2, n, 0.0);
                    int maxi = n < 8 ? 12 : 24;
                    for (int trial = 0; trial < 3; trial++) {
                        if (trial < 2) {
                            srand48(1234 + trial * 7 + n);
                            for (int d = 0; d < 2; d++) {
                                for (int i = 0; i < n; i++) coords[d][i] = drand48();
                                orthog1(n, coords[d]);
                            }
                        } else {
                            double **dc = new_arr(2, n, 0.0);
                            /* nodes with ND_pinned = 0: initLayout takes the
                             * drand48 arm per axis; the seed is reset first so
                             * the draws are the recorded battery's own */
                            srand48(424242);
                            /* opts = 2: the stresswt default; the coords feed
                             * BOTH exp legs below */
                            if (stress_majorization_kD_mkernel(
                                    b.g, n, dc, b.nodes, 2, 2,
                                    model, maxi) < 0) {
                                free_arr(dc);
                                continue;
                            }
                            memcpy(coords[0], dc[0], sizeof(double) * (size_t)n);
                            memcpy(coords[1], dc[1], sizeof(double) * (size_t)n);
                            free_arr(dc);
                        }
                        float *fc0 = malloc(sizeof(float) * (size_t)n);
                        float *fc1 = malloc(sizeof(float) * (size_t)n);
                        for (int i = 0; i < n; i++) {
                            fc0[i] = (float)coords[0][i];
                            fc1[i] = (float)coords[1][i];
                        }
                        float *cco[2] = { fc0, fc1 };
                        int laplen = n * (n + 1) / 2;
                        for (int exp = 1; exp <= 2; exp++) {
                            float *lap2 = malloc(sizeof(float) * (size_t)laplen);
                            memcpy(lap2, dij, sizeof(float) * (size_t)laplen);
                            if (exp == 2) square_vec(laplen, lap2);
                            invert_vec(laplen, lap2);
                            site2(lap2, cco, n, 2, exp, model, cs);
                            free(lap2);
                        }
                        free(fc0); free(fc1);
                    }
                    free_arr(coords);
                    free(dij);
                    free_bgraph(&b);
                    cs++;
                }
            }
        }
    }

    /* ---- Leg C: end-to-end differential (reference vs DegType-double twin),
     * over dim in {2,3} x pinned in {none, half P_PIN} x weighted x model x
     * exp -- the pinned cases drive the havePinned CG arm (copy_vectorf +
     * the isFixed filter), dim=3 drives the third axis of the site-2
     * distance loop */
    for (size_t nidx = 0; nidx < sizeof(ns) / sizeof(ns[0]); nidx++) {
        for (int weighted = 0; weighted < 2; weighted++) {
            for (int model = 0; model <= 3; model++) {
                for (int exp = 1; exp <= 2; exp++) {
                    for (int dim = 2; dim <= 3; dim++) {
                        for (int pinned = 0; pinned < 2; pinned++) {
                            int n = ns[nidx];
                            BGraph b;
                            memset(&b, 0, sizeof(b));
                            bseed(0xDEADBEEFCAFEBABEULL ^
                                  ((uint64_t)n * 977 + (uint64_t)weighted * 31 +
                                   (uint64_t)model * 7 + (uint64_t)exp * 5 +
                                   (uint64_t)dim * 3 + (uint64_t)pinned));
                            gen_bgraph(&b, n, 2 + ((int)nidx & 3), weighted);
                            if (pinned) {
                                for (int i = 0; i < n; i += 2)
                                    ND_pinned(b.nodes[i]) = 3; /* P_PIN */
                            }
                            int maxi = n < 8 ? 30 : 60;
                            double **ra = new_arr(dim, n, 0.0),
                                   **rb = new_arr(dim, n, 0.0);
                            /* Neither entry draws rand() on this path (opts
                             * carries no smart_init); both draw the same
                             * drand48 sequence inside initLayout, so the seed
                             * is reset before each. */
                            srand48(987654321);
                            int v1 = stress_majorization_kD_mkernel(
                                b.g, n, ra, b.nodes, dim, exp, model, maxi);
                            srand48(987654321);
#ifdef SELF_TEST
                            /* control: the reference against ITSELF -- any
                             * diff here is probe state leakage, not width */
                            int v2 = stress_majorization_kD_mkernel(
                                b.g, n, rb, b.nodes, dim, exp, model, maxi);
#else
                            int v2 = mkernel_f64(b.g, n, rb, b.nodes, dim, exp,
                                                 model, maxi);
#endif
                            e2e_cases++;
                            if ((v1 < 0) != (v2 < 0)) {
                                e2e_diffs++;
                                fprintf(stderr,
                                        "DIFF E2E model=%d case=%d rv %d vs %d\n",
                                        model, cs, v1, v2);
                            } else if (v1 >= 0 &&
                                       memcmp(ra[0], rb[0],
                                              sizeof(double) * (size_t)(dim * n)) != 0) {
                                e2e_diffs++;
                                for (int i = 0; i < dim * n; i++) {
                                    if (ra[0][i] != rb[0][i]) {
                                        fprintf(stderr,
                                                "DIFF E2E model=%d case=%d "
                                                "slot=%d ref=%.17g f64=%.17g\n",
                                                model, cs, i, ra[0][i], rb[0][i]);
                                        break;
                                    }
                                }
                            }
                            free_arr(ra); free_arr(rb);
                            free_bgraph(&b);
                            cs++;
                        }
                    }
                }
            }
        }
    }

    printf("SITE1 cases=%ld diffs=%ld\n", site1_cases, site1_diffs);
    printf("SITE2 cases=%ld diffs=%ld\n", site2_cases, site2_diffs);
    printf("F64EXACT cells=%ld maybe-inexact=%ld maxspread=%d\n",
           cells_total, cells_maybe_inexact, max_spread_bits);
    printf("E2E cases=%ld bytewise-diffs=%ld\n", e2e_cases, e2e_diffs);
    printf("VERDICT %s\n",
           (site1_diffs || site2_diffs || e2e_diffs) ? "EVER-DIFFERS" : "NEVER");
    return 0;
}
