/* trap_probe.c — dumps construct_trapezoids' output for the partition_probe
 * fixture, so the Rust transcription bit-compares the Seidel pass. */
#include <stdio.h>
#include <ortho/partition.h>
#include <common/boxes.h>
#include <ortho/trap.h>

void monotonate_trapezoids(int nsegs, segment_t *seg, traps_t *tr, int flip, boxes_t *decomp);
static void convert(boxf bb, int flip, int ccw, pointf *pts) {
    pts[0] = bb.LL;
    pts[2] = bb.UR;
    if (ccw) { pts[1].x = bb.UR.x; pts[1].y = bb.LL.y; pts[3].x = bb.LL.x; pts[3].y = bb.UR.y; }
    else     { pts[1].x = bb.LL.x; pts[1].y = bb.UR.y; pts[3].x = bb.UR.x; pts[3].y = bb.LL.y; }
    if (flip) { for (int i = 0; i < 4; i++) { pointf t = pts[i]; pts[i].x = t.y; pts[i].y = t.x; } }
}
static int store(segment_t *seg, int first, pointf *pts) {
    int last = first + 4 - 1, j = 0;
    for (int i = first; i <= last; i++, j++) {
        if (i == first)      { seg[i].next = first+1; seg[i].prev = last; }
        else if (i == last)  { seg[i].next = first;   seg[i].prev = last-1; }
        else                 { seg[i].next = i+1;     seg[i].prev = i-1; }
        seg[i].is_inserted = false;
        seg[seg[i].prev].v1 = seg[i].v0 = pts[j];
    }
    return last+1;
}
int main(void) {
    cell cells[2];
    cells[0].bb.LL.x = -9;  cells[0].bb.LL.y = 0;
    cells[0].bb.UR.x = 45;  cells[0].bb.UR.y = 36;
    cells[1].bb.LL.x = 63;  cells[1].bb.LL.y = 0;
    cells[1].bb.UR.x = 117; cells[1].bb.UR.y = 36;
    boxf bb = {-45, -72, 153, 72};
    int nsegs = 4 * 3;
    segment_t segs[13] = {0};
    pointf pts[4];
    convert(bb, 0, 1, pts); int i = store(segs, 1, pts);
    for (int j = 0; j < 2; j++) { convert(cells[j].bb, 0, 0, pts); i = store(segs, i, pts); }
    int permute[12];
    srand48(173);
    for (int k = 0; k < nsegs; k++) permute[k] = k + 1;
    for (int k = 0; k < nsegs; k++) {
        size_t j2 = (size_t)((double)k + drand48() * (double)(nsegs - k));
        if (j2 != k) { int t = permute[k]; permute[k] = permute[j2]; permute[j2] = t; }
    }
    printf("permute:");
    for (int k = 0; k < nsegs; k++) printf(" %d", permute[k]);
    printf("\nsegs:\n");
    for (int k = 1; k <= nsegs; k++)
        printf("s %d (%g,%g)(%g,%g) n=%d p=%d\n", k, segs[k].v0.x, segs[k].v0.y,
               segs[k].v1.x, segs[k].v1.y, segs[k].next, segs[k].prev);
    traps_t tr = construct_trapezoids(nsegs, segs, permute);
    printf("ntraps %zu\n", LIST_SIZE(&tr));
    boxes_t decomp = {0};
    monotonate_trapezoids(nsegs, segs, &tr, 0, &decomp);
    printf("ndecomp %zu\n", LIST_SIZE(&decomp));
    for (size_t k = 0; k < LIST_SIZE(&decomp); k++) {
        boxf *b = LIST_AT(&decomp, k);
        printf("d %g %g %g %g\n", b->LL.x, b->LL.y, b->UR.x, b->UR.y);
    }
    for (size_t k = 0; k < LIST_SIZE(&tr); k++) {
        trap_t *t = LIST_AT(&tr, k);
        printf("t %d %d (%g,%g)(%g,%g) u %zu %zu d %zu %zu sink %zu usave %zu uside %d v%d\n",
               t->lseg, t->rseg, t->hi.x, t->hi.y, t->lo.x, t->lo.y,
               t->u0, t->u1, t->d0, t->d1, t->sink, t->usave, t->uside, t->is_valid);
    }
    return 0;
}
