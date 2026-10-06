/* math_probe.c -- libm ground-truth probe for the W5 transcendentals.
 *
 * FloatLawNotes (neato.allium) note 2 generalizes the T9 ledger #34 cbrt
 * lesson: rustc may lower an f64 math intrinsic to compiler-builtins'
 * pure-Rust libm port instead of this machine's libm, and that port
 * disagrees with glibc in the last ULP on real input fractions.  The W5
 * solvers load on exp/log/pow/hypot/sin/cos, so each is bit-probed here
 * before the port trusts Rust's method of the same name.
 *
 * Consumers in the C (the battery ranges follow them):
 *   exp   sgd.c:216  eta = eta_max * exp(-lambda * t)          [-100, 5]
 *   log   sgd.c:193  lambda = log(eta_max/eta_min)/(MaxIter-1)  (0, 1e12]
 *   pow   stuff.c:482 D2E: scale = 1 / pow(sq, 1.5)            [0, 1e6]
 *   hypot sgd.c:22/:223  calculate_stress + the step mag      mixed
 *   cos/sin  neatoinit.c:896-897  initRegular's circle         [0, 100]
 *
 * Output format (parsed by graphviz/tests/neato_math_c.rs):
 *
 *   # <fn-name>
 *   <in-hex16> <out-hex16>\n
 *
 * Inputs come from a fixed LCG (the degtype_probe one) so the Rust reader
 * regenerates the identical battery; the values are printed as f64 BIT
 * PATTERNS so nothing rides on text formatting.  NaN/inf outputs are part
 * of the contract (pow(0, 1.5) = 0; huge hypots overflow to inf).
 *
 * Regenerables: outputs are NOT committed -- the Rust test re-runs this
 * probe and PANICS without a compiler (RULEBOOK 7.6).
 */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define N 10000

static uint64_t st;
static double nxt(void) {
    st = st * 6364136223846793005ULL + 1442695040888963407ULL;
    return (double)(st >> 11) / 9007199254740992.0; /* [0,1) */
}

static void dump(const char *name, double (*f)(double), double lo, double hi) {
    printf("# %s\n", name);
    for (int i = 0; i < N; i++) {
        double x = lo + (hi - lo) * nxt();
        double y = f(x);
        uint64_t a, b;
        memcpy(&a, &x, 8);
        memcpy(&b, &y, 8);
        printf("%016llx %016llx\n", (unsigned long long)a, (unsigned long long)b);
    }
}

static double p15(double x) { return pow(x, 1.5); }

int main(void) {
    st = 0x243F6A8885A308D3ULL;
    dump("exp", exp, -100.0, 5.0);
    dump("log", log, 1e-300, 1e12);
    dump("pow15", p15, 0.0, 1e6);
    dump("cos", cos, 0.0, 100.0);
    dump("sin", sin, 0.0, 100.0);
    /* hypot is binary -- dump x with y = the next draw, through the same
     * generator so the reader reproduces the pairs */
    printf("# hypot\n");
    for (int i = 0; i < N; i++) {
        double x = (nxt() - 0.5) * 2.0 * pow(10.0, (double)(i % 60) - 20.0);
        double y = (nxt() - 0.5) * 2.0 * pow(10.0, (double)((i * 7 + 3) % 60) - 20.0);
        double h = hypot(x, y);
        uint64_t a, b, c;
        memcpy(&a, &x, 8);
        memcpy(&b, &y, 8);
        memcpy(&c, &h, 8);
        printf("%016llx %016llx %016llx\n", (unsigned long long)a,
               (unsigned long long)b, (unsigned long long)c);
    }
    return 0;
}
