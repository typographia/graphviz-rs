#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <dlfcn.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>

static void *(*real_malloc)(size_t) = 0;
static void (*real_free)(void*) = 0;
static void *(*real_calloc)(size_t, size_t) = 0;
static void *(*real_realloc)(void*, size_t) = 0;
static int fd = -1;
static char buf[1 << 16];
static int buflen = 0;
__thread int in_hook = 0;

static void flushbuf(void) {
    if (buflen && fd >= 0) {
        write(fd, buf, buflen);
        buflen = 0;
    }
}

static void logline(char kind, void* p, size_t a, size_t b) {
    if (fd < 0) return;
    if (in_hook) return;
    in_hook = 1;
    buflen += snprintf(buf + buflen, sizeof(buf) - buflen - 64, "%c %p %zu %zu\n", kind, p, a, b);
    if (buflen > (int)sizeof(buf) - 256) flushbuf();
    in_hook = 0;
}

__attribute__((destructor)) static void fin(void) { flushbuf(); }

static void init(void) {
    const char* path = getenv("MTRACE_OUT");
    if (!path) return;
    fd = open(path, 1 << 0 /*WONLY*/ | 1 << 6 /*CREAT*/ | 1 << 10 /*TRUNC*/, 0644);
    real_malloc = dlsym(RTLD_NEXT, "malloc");
    real_free = dlsym(RTLD_NEXT, "free");
    real_calloc = dlsym(RTLD_NEXT, "calloc");
    real_realloc = dlsym(RTLD_NEXT, "realloc");
}

void* malloc(size_t n) {
    if (!real_malloc) init();
    void* p = real_malloc(n);
    logline('M', p, n, 0);
    return p;
}
void free(void* p) {
    if (!real_free) init();
    logline('F', p, 0, 0);
    real_free(p);
}
void* calloc(size_t a, size_t b) {
    if (!real_calloc) {
        // dlsym may call calloc; serve a static arena for the bootstrap
        static char bootstrap[1 << 16];
        static size_t used = 0;
        if (!real_calloc) {
            init();
            if (!real_calloc) {
                void* p = bootstrap + used;
                used += (a * b + 15) & ~15UL;
                return p;
            }
        }
    }
    void* p = real_calloc(a, b);
    logline('C', p, a * b, 0);
    return p;
}
void* realloc(void* old, size_t n) {
    if (!real_realloc) init();
    void* p = real_realloc(old, n);
    logline('R', p, n, (size_t)old);
    return p;
}
