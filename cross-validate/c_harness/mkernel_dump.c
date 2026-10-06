/* dumps the reference dense solver's d_coords for one fixed battery graph
 * after exactly maxi iterations with Epsilon=0 (maximal accumulation) */
#include <cgraph/cgraph.h>
#include <neatogen/neato.h>
#include <neatogen/stress.h>
#include <neatogen/matrix_ops.h>
#include <neatogen/conjgrad.h>
#include <neatogen/dijkstra.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define DegType long double

int main(int argc, char **argv) {
    /* fixed 3-node chain, unweighted */
    int n = 3;
    vtx_data *graph = calloc(n, sizeof(vtx_data));
    for (int i = 0; i < n; i++) {
        graph[i].edges = calloc(4, sizeof(int));
        graph[i].ewgts = calloc(4, sizeof(float));
    }
    /* node 0: edges 0(self),1 ; node 1: 1(self),0,2 ; node 2: 2(self),1 */
    graph[0].nedges = 2; graph[0].edges[0]=0; graph[0].edges[1]=1;
    graph[0].ewgts[0]=0; graph[0].ewgts[1]=1;
    graph[1].nedges = 3; graph[1].edges[0]=1; graph[1].edges[1]=2; graph[1].edges[2]=0;
    graph[1].ewgts[0]=0; graph[1].ewgts[1]=1; graph[1].ewgts[2]=1;
    graph[2].nedges = 2; graph[2].edges[0]=2; graph[2].edges[1]=1;
    graph[2].ewgts[0]=0; graph[2].ewgts[1]=1;

    Epsilon = 1e-4;
    Verbose = 0;
    /* real nodes with zero-filled records (ND_pinned = 0 -> initLayout's
     * drand48 arm) */
    Agraph_t *cg = agopen("probe", Agundirected, NULL);
    agbindrec(cg, "Agraphinfo_t", sizeof(Agraphinfo_t), true);
    node_t *nodes[3];
    char name[8];
    for (int i = 0; i < n; i++) {
        snprintf(name, sizeof(name), "n%d", i);
        nodes[i] = agnode(cg, name, 1);
        agbindrec(nodes[i], "Agnodeinfo_t", sizeof(Agnodeinfo_t), true);
        ND_pos(nodes[i]) = calloc(3, sizeof(double));
        ND_pinned(nodes[i]) = 0;
    }
    srand48(1); /* checkStart's default-seed state */
    double **coords = new_array(2, n, 0.0);
    int rv = stress_majorization_kD_mkernel(graph, n, coords, nodes, 2, 2, MODEL_SHORTPATH, 200);
    printf("rv=%d\n", rv);
    for (int i = 0; i < n; i++)
        printf("%.17g %.17g\n", coords[0][i], coords[1][i]);
    return 0;
}
