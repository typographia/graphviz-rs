/* oset_probe.c — the W3 differential gate for the Oset port of lib/cdt's
 * DT_OSET (dttree.c).  Links the reference build's own dttree.o and replays
 * an op script (stdin), dumping the raw tree shape after every op so the
 * Rust transcription bit-compares the splay history, not just the set
 * contents.  Two modes, the two live comparators:
 *
 *   ./oset_probe d   < ops   outer dict: key double, dcmpid (ortho.c:264-268)
 *   ./oset_probe p   < ops   inner dict: key paird, chancmpid (ortho.c:250-262)
 *
 * Op script lines:
 *   i V      dtinsert (V = double, or "P1:P2" in p mode)
 *   m V      dtmatch
 *   f        dtflatten + list order
 * The shape dump after each op is a preorder walk from dt->data.here with
 * the raw link fields (right / hl._left), so a corrupted shape can't hide.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cdt/cdt.h>

/* the chanItem/channel layout the disc offsets ride: key first, link last */
typedef struct { double v; long pad; Dtlink_t link; } DItem;
typedef struct { double p1, p2; long pad; Dtlink_t link; } PItem;

static int dcmpid(void *k1, void *k2) {
    const double *a = k1, *b = k2;
    return *a < *b ? -1 : (*a > *b ? 1 : 0);
}
/* ortho.c:250-262 verbatim (paird p1/p2) */
static int chancmpid(void *k1, void *k2) {
    const double *key1 = k1, *key2 = k2;
    if (key1[0] > key2[0]) {
        if (key1[1] <= key2[1]) return 0;
        return 1;
    }
    if (key1[0] < key2[0]) {
        if (key1[1] >= key2[1]) return 0;
        return -1;
    }
    return 0;
}

static Dtdisc_t Ddisc = { offsetof(DItem, v), sizeof(double),
                          offsetof(DItem, link), 0, 0, dcmpid };
static Dtdisc_t Pdisc = { offsetof(PItem, p1), sizeof(double) * 2,
                          offsetof(PItem, link), 0, 0, chancmpid };

static void dump(Dtlink_t *n, void *key, int pmode, int linkoff) {
    printf("(");
    if (pmode) {
        const double *k = key;
        printf("%g:%g", k[0], k[1]);
    } else {
        printf("%g", *(const double *)key);
    }
    if (n->hl._left) dump(n->hl._left, (char *)n->hl._left - linkoff, pmode, linkoff);
    else printf("-");
    if (n->right) dump(n->right, (char *)n->right - linkoff, pmode, linkoff);
    else printf("-");
    printf(")");
}

/* the shape dump: preorder "(key L R)" with "-" for absent children.
 * `_dtobj` for link>=0 is (char*)link - disc.link. */
static void dumpdt(Dt_t *dt, int pmode) {
    Dtlink_t *root = dt->data.here;
    if (!root) { printf("empty\n"); return; }
    dump(root, (char *)root - dt->disc->link, pmode, (int)dt->disc->link);
    printf("\n");
}

static void *objkey(Dtlink_t *n, Dtdisc_t *disc) {
    return (char *)n - disc->link + disc->key;
}

int main(int argc, char **argv) {
    int pmode = argc > 1 && argv[1][0] == 'p';
    Dtdisc_t *disc = pmode ? (Dtdisc_t *)&Pdisc : (Dtdisc_t *)&Ddisc;
    Dt_t *dt = dtopen(disc, Dtoset);
    char line[64];
    while (fgets(line, sizeof line, stdin)) {
        double k[2];
        if (line[0] == 'f') {
            printf("flat");
            for (Dtlink_t *n = dtflatten(dt); n; n = n->right) {
                double *v = objkey(n, disc);
                if (pmode) printf(" %g:%g", v[0], v[1]);
                else printf(" %g", v[0]);
            }
            printf("\n");
        } else if (line[0] == 'm' || line[0] == 'i') {
            int nf = pmode ? sscanf(line + 2, "%lf:%lf", &k[0], &k[1])
                           : sscanf(line + 2, "%lf", &k[0]);
            if (nf < 1 + pmode) continue;
            void *obj;
            if (pmode) {
                PItem *it = malloc(sizeof *it);
                it->p1 = k[0]; it->p2 = k[1]; it->pad = 0;
                memset(&it->link, 0, sizeof it->link);
                obj = it;
            } else {
                DItem *it = malloc(sizeof *it);
                it->v = k[0]; it->pad = 0;
                memset(&it->link, 0, sizeof it->link);
                obj = it;
            }
            void *r = line[0] == 'm' ? dtmatch(dt, obj) : dtinsert(dt, obj);
            if (line[0] == 'm')
                printf("match %s\n", r ? "hit" : "miss");
            else
                printf("insert %s\n", r && r != obj ? "dup" : "new");
            if (line[0] == 'i' && r && r != obj) free(obj); /* dtinsert kept the existing */
        }
        dumpdt(dt, pmode);
    }
    return 0;
}
