/* rng_probe.c -- RNG ground-truth probe for graphviz-rs' common/rng.rs.
 *
 * Prints raw RNG streams from this machine's libc (glibc) so the Rust
 * transcriptions can be bit-compared against them.  Three streams feed the
 * M2 engine waves (design doc 2026-10-03-m2-all-engines-design.md section 4):
 *
 *   rand()      glibc TYPE_3 additive feedback (r[i] = r[i-3] + r[i-31]
 *               mod 2^32, output (unsigned)r[i] >> 1), seeded by the 16807
 *               LCG warmup + 310 discards.  Consumers: stress.c pivots,
 *               fdp's zero-distance jitter, sfdp's srand(seed)/drand().
 *   drand48()   glibc's 48-bit LCG (X <- (0x5DEECE66D * X + 0xB) mod 2^48),
 *               printed as f64 BIT PATTERNS so the double assembly is pinned
 *               exactly, not guessed.  Consumers: neato initLayout, fdp
 *               cluster interiors, KK initial positions.
 *   randomkit   graphviz's bundled MT19937 (lib/neatogen/randomkit.c),
 *               printed both as raw rk_random words and as rk_interval(max)
 *               values for max = 0.. (the sgd.c fisheryates_shuffle shape).
 *
 * Output format (parsed by graphviz/tests/rng_c.rs):
 *
 *   # <stream-name>
 *   <hex value>\n      (u64 for rand/rand48-skip; f64 bits as %016x for
 *                       drand48; u64 for randomkit)
 *
 * The stream names are stable identifiers; do not rename them without
 * updating the Rust reader.
 *
 * Build & run (the Rust test does this on the fly):
 *   cc -O2 rng_probe.c -o rng_probe && ./rng_probe > rng_probe.txt
 *
 * Regenerables: the .txt outputs are NOT committed (gitignored, like the
 * goldens) -- the test re-runs this probe when a compiler is present and
 * PANICS with instructions when it is not (RULEBOOK 7.6: an oracle-required
 * gate never skips silently).
 */

#include <stdio.h>
#include <stdlib.h>

#define N 100000

static void dump_rand_stream(const char *name, unsigned int seed, int use_srand) {
  int i;
  if (use_srand) {
    srand(seed);
  } /* else: the implicit glibc state, never srand'ed (== srand(1) state) */
  printf("# %s\n", name);
  for (i = 0; i < N; i++) {
    /* rand() is 31-bit; print through unsigned long so the lines are
     * uniform u64 hex for every stream. */
    printf("%lx\n", (unsigned long)(unsigned int)rand());
  }
}

static void dump_drand48_stream(const char *name, long seed) {
  int i;
  srand48(seed);
  printf("# %s\n", name);
  for (i = 0; i < N; i++) {
    double d = drand48();
    /* Bit pattern of the double: pins the exact assembly, not the value. */
    unsigned long bits;
    unsigned char *p = (unsigned char *)&d;
    int k;
    for (k = 0, bits = 0; k < (int)sizeof(double); k++) {
      /* little-endian assemble; the test only needs consistent bytes */
      bits |= (unsigned long)p[k] << (8 * k);
    }
    printf("%lx\n", bits);
  }
}

/* randomkit is compiled straight out of the graphviz tree; the reference
 * build has the objects, but probing standalone is simpler: the two
 * functions below are a verbatim transcription of randomkit.c's
 * rk_seed/rk_random/rk_interval for probe purposes... they are NOT a
 * transcription shortcut for the port (graphviz/tests/rng_c.rs compares the
 * RUST transcription against these values, which came from randomkit.c's
 * algorithm typed in here line-for-line from
 * lib/neatogen/randomkit.c:76-169). */

#define RK_STATE_LEN 624
#define RK_N 624
#define RK_M 397
#define RK_MATRIX_A 0x9908b0dfUL
#define RK_UPPER_MASK 0x80000000UL
#define RK_LOWER_MASK 0x7fffffffUL

typedef struct {
  unsigned long key[RK_STATE_LEN];
  int pos;
} rk_state;

static void probe_rk_seed(unsigned long seed, rk_state *state) {
  int pos;
  seed &= 0xffffffffUL;
  for (pos = 0; pos < RK_STATE_LEN; pos++) {
    state->key[pos] = seed;
    seed = (1812433253UL * (seed ^ (seed >> 30)) + pos + 1) & 0xffffffffUL;
  }
  state->pos = RK_STATE_LEN;
}

static unsigned long probe_rk_random(rk_state *state) {
  unsigned long y;
  if (state->pos == RK_STATE_LEN) {
    int i;
    for (i = 0; i < RK_N - RK_M; i++) {
      y = (state->key[i] & RK_UPPER_MASK) | (state->key[i + 1] & RK_LOWER_MASK);
      state->key[i] =
          state->key[i + RK_M] ^ (y >> 1) ^ ((y & 1) * RK_MATRIX_A);
    }
    for (; i < RK_N - 1; i++) {
      y = (state->key[i] & RK_UPPER_MASK) | (state->key[i + 1] & RK_LOWER_MASK);
      state->key[i] =
          state->key[i + (RK_M - RK_N)] ^ (y >> 1) ^ ((y & 1) * RK_MATRIX_A);
    }
    y = (state->key[RK_N - 1] & RK_UPPER_MASK) | (state->key[0] & RK_LOWER_MASK);
    state->key[RK_N - 1] =
        state->key[RK_M - 1] ^ (y >> 1) ^ ((y & 1) * RK_MATRIX_A);
    state->pos = 0;
  }
  y = state->key[state->pos++];
  y ^= (y >> 11);
  y ^= (y << 7) & 0x9d2c5680UL;
  y ^= (y << 15) & 0xefc60000UL;
  y ^= (y >> 18);
  return y;
}

/* ULONG_MAX > 0xffffffff on this platform (LP64): rk_ulong concatenates two
 * rk_random words and rk_interval takes the single-word path up to
 * 0xffffffff.  Both shapes are probed. */
static unsigned long probe_rk_ulong(rk_state *state) {
  return (probe_rk_random(state) << 32) | probe_rk_random(state);
}

static unsigned long probe_rk_interval(unsigned long max, rk_state *state) {
  unsigned long mask = max, value;
  if (max == 0) {
    return 0;
  }
  mask |= mask >> 1;
  mask |= mask >> 2;
  mask |= mask >> 4;
  mask |= mask >> 8;
  mask |= mask >> 16;
  mask |= mask >> 32;
  if (max <= 0xffffffffUL) {
    while ((value = (probe_rk_random(state) & mask)) > max) {
    }
  } else {
    while ((value = (probe_rk_ulong(state) & mask)) > max) {
    }
  }
  return value;
}

int main(void) {
  int i;
  rk_state st;

  dump_rand_stream("rand-default", 0, 0);
  dump_rand_stream("rand-1", 1, 1);
  dump_rand_stream("rand-123", 123, 1);
  dump_rand_stream("rand-42", 42, 1);
  /* high-bit seed: pins the signed 16807 warmup's negative-word handling */
  dump_rand_stream("rand-4294967295", 4294967295u, 1);

  dump_drand48_stream("drand48-1", 1);
  dump_drand48_stream("drand48-123", 123);

  probe_rk_seed(0, &st);
  printf("# rk-0-raw\n");
  for (i = 0; i < N; i++) {
    printf("%lx\n", probe_rk_random(&st));
  }

  /* the sgd.c fisheryates_shuffle consumption shape: max = i */
  probe_rk_seed(0, &st);
  printf("# rk-0-interval-i\n");
  for (i = 0; i < N - 1; i++) {
    printf("%lx\n", probe_rk_interval((unsigned long)i, &st));
  }

  /* a >32-bit max exercises the rk_ulong path */
  probe_rk_seed(0, &st);
  printf("# rk-0-interval-big\n");
  for (i = 0; i < 1000; i++) {
    printf("%lx\n",
           probe_rk_interval(0xfffffffffffffffeUL - (unsigned long)i, &st));
  }

  return 0;
}
