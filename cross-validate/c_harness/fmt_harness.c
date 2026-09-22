/* fmt_harness -- glibc printf oracle for %.*f cross-validation (Task 4).
 *
 * Usage: fmt_harness f|e|g prec v1 v2 ...
 * Effect: prints one formatted value per line (the brief's sketch omitted the
 * newline that its own "one result per line" contract requires; added here).
 *
 * Compiled on the fly by graphviz/tests/fmt_c.rs through `cc`.  Per the
 * no-runtime-dependency constraint there is no build-system wiring: if no C
 * compiler is available the Rust side prints a skip notice and passes.
 */
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: %s f|e|g prec v1 v2 ...\n", argv[0]);
        return 1;
    }
    int prec = atoi(argv[2]);
    char spec[16];
    snprintf(spec, sizeof spec, "%%.%d%s", prec, argv[1]);
    for (int i = 3; i < argc; i++) {
        printf(spec, strtod(argv[i], NULL));
        putchar('\n');
    }
    return 0;
}
