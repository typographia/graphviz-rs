#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <dlfcn.h>
#include <unistd.h>
#include <fcntl.h>
#include <execinfo.h>
#include <string.h>

static void *(*real_malloc)(size_t) = 0;
static void (*real_free)(void*) = 0;
static void *(*real_calloc)(size_t, size_t) = 0;
static int fd = -1;
static char buf[1 << 16];
static int buflen = 0;
__thread int in_hook = 0;
static void flushbuf(void) {
    if (buflen && fd >= 0) { write(fd, buf, buflen); buflen = 0; }
}
__attribute__((destructor)) static void fin(void) { flushbuf(); }
// track the request size per pointer (small hash)
#define NSLOT (1 << 20)
static struct { void* p; size_t n; } slots[NSLOT];
static size_t slot_of(void* p) { return ((unsigned long)p >> 4) & (NSLOT - 1); }
static void remember(void* p, size_t n) {
    if (!p) return;
    size_t i = slot_of(p);
    while (slots[i].p && slots[i].p != p) i = (i + 1) & (NSLOT - 1);
    slots[i].p = p; slots[i].n = n;
}
static size_t sizeof_(void* p) {
    if (!p) return 0;
    size_t i = slot_of(p);
    while (slots[i].p) {
        if (slots[i].p == p) return slots[i].n;
        i = (i + 1) & (NSLOT - 1);
    }
    return 0;
}
static void log_ev(char kind, void* p, size_t n) {
    if (fd < 0 || in_hook) return;
    size_t sz = (kind == 'F') ? sizeof_(p) : n;
    if (sz < 89 || sz > 112) return;
    in_hook = 1;
    void* bt[8];
    int nb = backtrace(bt, 8);
    char** sy = nb > 0 ? backtrace_symbols(bt, nb) : 0;
    buflen += snprintf(buf + buflen, sizeof(buf) - buflen - 512, "%c %p %zu |", kind, p, sz);
    for (int i = 0; i < nb && i < 5; i++)
        buflen += snprintf(buf + buflen, sizeof(buf) - buflen - 512, " %s", sy[i]);
    buflen += snprintf(buf + buflen, sizeof(buf) - buflen - 512, "\n");
    free(sy);
    if (buflen > (int)sizeof(buf) - 1024) flushbuf();
    in_hook = 0;
}
static void init(void) {
    const char* path = getenv("MTRACE_OUT");
    if (!path) return;
    fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    real_malloc = dlsym(RTLD_NEXT, "malloc");
    real_free = dlsym(RTLD_NEXT, "free");
    real_calloc = dlsym(RTLD_NEXT, "calloc");
}
void* malloc(size_t n) {
    if (!real_malloc) init();
    void* p = real_malloc(n);
    remember(p, n);
    log_ev('M', p, n);
    return p;
}
void free(void* p) {
    if (!real_free) init();
    log_ev('F', p, 0);
    real_free(p);
}
void* calloc(size_t a, size_t b) {
    if (!real_calloc) {
        static char boot[1 << 16];
        static size_t used = 0;
        init();
        if (!real_calloc) {
            void* p = boot + used;
            used += (a * b + 15) & ~15UL;
            return p;
        }
    }
    void* p = real_calloc(a, b);
    remember(p, a * b);
    log_ev('C', p, a * b);
    return p;
}
