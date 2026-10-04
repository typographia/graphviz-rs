/* partition_probe.c — the W3 bit gate for the ortho router's partition():
 * links the reference build's own lib/ortho objects and dumps the tile list
 * for a fixed input, so the Rust transcription bit-compares against C. */
#include <stdio.h>
#include <ortho/partition.h>
#include <ortho/maze.h>

int main(void) {
    /* the dbg_route fixture: two 54x36 node boxes at (18,18) and (90,18) */
    cell cells[2];
    cells[0].bb.LL.x = -9;  cells[0].bb.LL.y = 0;
    cells[0].bb.UR.x = 45;  cells[0].bb.UR.y = 36;
    cells[1].bb.LL.x = 63;  cells[1].bb.LL.y = 0;
    cells[1].bb.UR.x = 117; cells[1].bb.UR.y = 36;
    boxf bb = {-45, -72, 153, 72};
    size_t nrects = 0;
    boxf *rects = partition(cells, 2, &nrects, bb);
    printf("nrects %zu\n", nrects);
    for (size_t i = 0; i < nrects; i++) {
        printf("r %g %g %g %g\n", rects[i].LL.x, rects[i].LL.y, rects[i].UR.x, rects[i].UR.y);
    }
    return 0;
}
