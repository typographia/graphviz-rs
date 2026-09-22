/* fmt_harness -- glibc printf oracle for %.*f cross-validation (Task 4).
 *
 * Usage: fmt_harness f|e|g prec v1 v2 ...
 * Effect: prints one formatted value per line (the brief's sketch omitted the
 * newline that its own "one result per line" contract requires; added here).
 *
 * Dispatch uses literal "%.*<conv>\n" formats: no dynamic format string (no
 * -Wformat-security noise) and no spec-buffer truncation ceiling.
 *
 * Compiled on the fly by graphviz/tests/fmt_c.rs through `cc`.  Per the
 * no-runtime-dependency constraint there is no build-system wiring: a missing
 * C compiler makes the Rust side print a skip notice and pass, while a failed
 * build with a compiler present is a hard error.
 */
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: %s f|e|g prec v1 v2 ...\n", argv[0]);
        return 1;
    }
    int prec = atoi(argv[2]);
    if (prec < 0) {
        fprintf(stderr, "prec must be >= 0, got %d\n", prec);
        return 1;
    }
    char conv = argv[1][0];
    for (int i = 3; i < argc; i++) {
        double v = strtod(argv[i], NULL);
        switch (conv) {
        case 'e':
            printf("%.*e\n", prec, v);
            break;
        case 'g':
            printf("%.*g\n", prec, v);
            break;
        default: /* 'f' */
            printf("%.*f\n", prec, v);
            break;
        }
    }
    return 0;
}
