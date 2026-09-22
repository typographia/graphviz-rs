/* tspan_harness.c -- C reference oracle for the graphviz-rs textspan LUT port.
 *
 * Modes:
 *   tspan checksum     print whole-table FNV-1a-64 checksum, then the number
 *                      of family entries, then the number of family names
 *                      (one value per line).  This is the transcription gate:
 *                      graphviz/tests/textspan_c.rs recomputes the same
 *                      checksum over the Rust table and must match exactly.
 *   tspan              read lines "<fontname> <bold> <italic> <text>" from
 *                      stdin (text = rest of line, spaces allowed, trailing
 *                      whitespace stripped only as line ending) and print the
 *                      estimated width of each line with "%.17g".
 *
 * The upstream table (all_font_metrics) is `static` inside
 * lib/common/textspan_lut.c, so we include that translation unit directly to
 * reach it.  Its only out-of-line dependencies are warning helpers
 * (emit_once/agwarningf); they are stubbed out here because stderr diagnostics
 * are not part of the compared behaviour.  agxbuf is header-only upstream.
 *
 * Build (from the repo root; CONFIG_DIR must contain an empty config.h):
 *
 *   mkdir -p /tmp/tspan_build && : > /tmp/tspan_build/config.h
 *   cc -O2 -I/tmp/tspan_build -I$GV_C/lib -I$GV_C/lib/common \
 *       cross-validate/c_harness/tspan_harness.c -o /tmp/tspan_build/tspan
 *
 * where $GV_C is the checkout of graphviz 16.1.0.  Run the Rust cross-check
 * with TSPAN_HARNESS=/tmp/tspan_build/tspan cargo test -p graphviz-rs.
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* --- standalone-link stubs (warning paths only; no effect on widths) ----- */

bool emit_once(char *message) {
  (void)message;
  return false;
}

void agwarningf(const char *fmt, ...) { (void)fmt; }

/* --- upstream code under test ------------------------------------------- */

#include "textspan_lut.c"

/* --- whole-table checksum, mirrored byte-for-byte in Rust ---------------- */

static uint64_t fnv1a_mix(uint64_t h, uint8_t byte) {
  h ^= byte;
  h *= UINT64_C(0x100000001b3);
  return h;
}

static void table_checksum(uint64_t *out_hash, size_t *out_families,
                           size_t *out_names) {
  uint64_t h = UINT64_C(0xcbf29ce484222325);
  size_t families = 0;
  size_t names = 0;

  for (size_t i = 0; i < all_font_metrics_len; ++i) {
    const struct FontFamilyMetrics *f = &all_font_metrics[i];
    ++families;
    for (size_t j = 0; f->font_name[j] != NULL; ++j) {
      ++names;
      for (const char *p = f->font_name[j]; *p != '\0'; ++p)
        h = fnv1a_mix(h, (uint8_t)*p);
      h = fnv1a_mix(h, 0xff); // name terminator
    }
    uint64_t units_per_em = (uint64_t)f->units_per_em; // 2048 / 1000: exact
    for (int k = 0; k < 8; ++k)
      h = fnv1a_mix(h, (uint8_t)((units_per_em >> (8 * k)) & 0xff));
    const short *const variants[4] = {
        f->widths_regular, f->widths_bold, f->widths_italic,
        f->widths_bold_italic,
    };
    for (int a = 0; a < 4; ++a) {
      for (int c = 0; c < 128; ++c) {
        uint16_t v = (uint16_t)variants[a][c]; // -1 -> 0xffff
        h = fnv1a_mix(h, (uint8_t)(v & 0xff));
        h = fnv1a_mix(h, (uint8_t)(v >> 8));
      }
    }
  }

  *out_hash = h;
  *out_families = families;
  *out_names = names;
}

/* --- width oracle -------------------------------------------------------- */

static int split3(char *line, char **bold, char **italic, char **text) {
  char *sp1 = strchr(line, ' ');
  if (sp1 == NULL)
    return -1;
  *sp1 = '\0';
  char *sp2 = strchr(sp1 + 1, ' ');
  if (sp2 == NULL)
    return -1;
  *sp2 = '\0';
  char *sp3 = strchr(sp2 + 1, ' ');
  if (sp3 == NULL)
    return -1;
  *sp3 = '\0';
  *bold = sp1 + 1;
  *italic = sp2 + 1;
  *text = sp3 + 1;
  return 0;
}

int main(int argc, char **argv) {
  if (argc == 2 && strcmp(argv[1], "checksum") == 0) {
    uint64_t h;
    size_t families;
    size_t names;
    table_checksum(&h, &families, &names);
    printf("%016llx\n%zu\n%zu\n", (unsigned long long)h, families, names);
    return 0;
  }
  if (argc != 1) {
    fprintf(stderr, "usage: %s [checksum]\n", argv[0]);
    return 2;
  }

  char line[16384];
  while (fgets(line, sizeof line, stdin) != NULL) {
    size_t n = strlen(line);
    while (n > 0 && (line[n - 1] == '\n' || line[n - 1] == '\r'))
      line[--n] = '\0';
    char *bold;
    char *italic;
    char *text;
    if (split3(line, &bold, &italic, &text) != 0) {
      fprintf(stderr, "malformed line (want \"fontname bold italic text\"): "
                      "\"%s\"\n",
              line);
      return 1;
    }
    double width = estimate_text_width_1pt(line, text, bold[0] != '0',
                                           italic[0] != '0');
    printf("%.17g\n", width);
  }
  return 0;
}
