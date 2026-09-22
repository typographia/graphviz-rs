/* cdt_order.c -- enumeration-order truth harness for libcdt (Graphviz 16.1.0).
 *
 * Reads commands from stdin, applies them to a Dtset dictionary using the
 * same discipline shape cgraph uses for its string-keyed node/edge dicts
 * (key = offset of a char* name field, size = -1 => NUL-terminated string key
 * hashed with dtstrhash(key, -1) and compared with strcmp), then prints the
 * objects in dtfirst/dtnext enumeration order.
 *
 *   key     insert "key" (dtinsert; a duplicate key keeps the stored object)
 *   -key    delete "key" (dtdelete; unknown keys are ignored)
 *   ?key    look up "key" (dtsearch without inserting; a hit that is not its
 *           bucket's chain head is moved to the front, so interleaved probes
 *           change the order dtfirst/dtnext report afterwards)
 *
 * That order is the ground truth for graphviz-rs' `Dict::iter()`: it must be
 * identical, because cgraph's node/edge processing order follows it.
 *
 * Build (no graphviz install needed; cdt only needs an empty config.h).
 * GV_C is a checkout of the C graphviz sources, $tmp must contain an empty
 * config.h, and the cdt objects come from lib/cdt in that checkout:
 *   cc -O2 -I"$tmp" -I"$GV_C/lib" -I"$GV_C/lib/cdt" cdt_order.c dtopen.c ...
 *
 * Build against an installed reference tree instead (preferred when present):
 *   cc -O2 -I"$REF/include" cdt_order.c "$REF/lib/libcdt.a" -o cdt_order
 *
 * Usage: cdt_order < keys.txt > order.txt
 */

#include <cdt/cdt.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* cgraph keys off a char* field inside the object (e.g. Agsym_t.name), so the
 * harnessed object is the minimal such struct; offsetof(..., name) == 0. */
typedef struct {
  char *name;
} Keyobj_t;

static void freeobj(void *obj) { free(obj); }

int main(void) {
  Dtdisc_t disc = {0};
  disc.key = 0;        /* offsetof(Keyobj_t, name) */
  disc.size = -1;      /* NUL-terminated string key => dtstrhash(key, -1) */
  disc.link = -1;      /* external objects => cdt wraps them in Dthold_t */
  disc.freef = freeobj;

  Dt_t *d = dtopen(&disc, Dtset);
  if (!d) {
    fprintf(stderr, "cdt_order: dtopen failed\n");
    return 1;
  }

  char line[8192];
  while (fgets(line, sizeof line, stdin)) {
    line[strcspn(line, "\n")] = 0;

    if (line[0] == '-') { /* "-key": delete */
      Keyobj_t probe;
      probe.name = line + 1;
      dtdelete(d, &probe);
      continue;
    }

    if (line[0] == '?') { /* "?key": dtsearch probe, no insert */
      Keyobj_t probe;
      probe.name = line + 1;
      (void)dtsearch(d, &probe);
      continue;
    }

    Keyobj_t *o = malloc(sizeof(Keyobj_t));
    if (!o) {
      fprintf(stderr, "cdt_order: out of memory\n");
      return 1;
    }
    o->name = strdup(line);
    /* On a Dtset, dtinsert returns the already-stored object when the key is
     * present; drop our copy in that case (cdt itself does not free it). */
    if (dtinsert(d, o) != (void *)o)
      freeobj(o);
  }

  for (void *obj = dtfirst(d); obj; obj = dtnext(d, obj))
    puts(((Keyobj_t *)obj)->name);

  dtclose(d);
  return 0;
}
