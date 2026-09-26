/* scan_dump -- token-stream truth for the scan.l lexer (Task 16 harness).
 *
 * Drives the *reference build's* generated scanner (`lib/cgraph/scan.c`,
 * the flex output of the drift-checked scan.l) as a standalone filter: raw
 * input on stdin, the token stream on stdout.  `graphviz/tests/lexer_c.rs`
 * compiles it on the fly and compares it against the Rust lexer.
 *
 * Output contract (the blank-line blind-spot fix): the WHOLE token stream is
 * ONE line — tokens separated by single spaces, every text byte that could
 * disturb the line structure percent-escaped ('%' -> %25, ' ' -> %20, bytes
 * < 0x20 or >= 0x7f -> %XX).  An empty qstring, a token holding a newline or
 * a high byte therefore cannot collapse into a blank/ambiguous line, which is
 * exactly what the earlier /tmp harness (one token per line, blank lines
 * dropped by the comparator) could not see.  The token line is followed by
 * one line per agerr message (`chkNum` warnings, scanner diagnostics),
 * captured with agseterrf, each `MSG:<escaped>`.
 *
 * Token vocabulary — what the Rust side (`graphviz::cgraph::lexer::Tok`)
 * maps onto exactly:
 *
 *   KW:graph KW:digraph KW:node KW:edge KW:subgraph KW:strict
 *                          the literal keyword rules
 *   ATOM:<text>            {NAME} and {NUMBER} alike (both return T_atom in
 *                          C; the port's Tok::Id / Tok::Num distinction is
 *                          its own and covered by its unit tests — this
 *                          harness pins the scanned *text*, where the
 *                          chkNum/yyless behaviour lives)
 *   QATOM:<text>           "…" and <…> (both return T_qatom in C; the port's
 *                          Tok::Str / Tok::Html split is likewise its own)
 *   EDGEOP                 "->" / "--" in their graph-type context
 *   T<byte>                any single-character token, '-' included
 *   EOF                    the '@' sentinel or end of input
 *
 * Build (done by the test, not by any build system):
 *   cc -O1 -DHAVE_CONFIG_H -I"$GV/lib/cgraph" -I"$GV/lib/cdt" -I"$GV/lib" \
 *      -I"$GV" scan_dump.c "$GV/lib/cgraph/scan.c" \
 *      "$REF/lib/libcgraph.a" "$REF/lib/libcdt.a" -o scan_dump
 * where $GV is the 16.1.0 worktree (GV_C_REF, default
 * ~/src.svg/graphviz-16.1.0; its scan.c/scan.l are the ones SETUP.md's drift
 * check covers) and $REF the installed reference root (cross-validate/ref-root).
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <cgraph/cgraph.h>
#include <grammar.h>

/* aaglex/aaglex_init_extra/aaglex_destroy come from grammar.h and cghdr.h,
 * both pulled in through <grammar.h>; the definitions themselves are in the
 * separately-compiled scan.c */

/* ---------------------------------------------------------------------------
 * percent-escaping: single-line-safe, comparator-friendly token text.
 */
static void dump_text(const char *s) {
    static const char hex[] = "0123456789ABCDEF";
    for (const unsigned char *p = (const unsigned char *)s; *p; p++) {
        unsigned char c = *p;
        if (c == '%') {
            fputs("%25", stdout);
        } else if (c == ' ') {
            fputs("%20", stdout);
        } else if (c < 0x20 || c >= 0x7f) {
            fputc('%', stdout);
            fputc(hex[c >> 4], stdout);
            fputc(hex[c & 15], stdout);
        } else {
            fputc(c, stdout);
        }
    }
}

/* ---------------------------------------------------------------------------
 * error/warning capture.  agseterrf hands every formatted agerr message to
 * us instead of letting it reach stderr — note agerror.c's `out` splits one
 * report into three calls (the level word, ": ", then the text, which it
 * frees itself), so the capture reassembles: the level word opens a message
 * tagged MSGW:/MSGE:, the separator is dropped, further text appends.
 */
#define MAX_MSGS 4096
static char *msgs[MAX_MSGS];
static int nmsgs;

static void append_piece(const char *text) {
    char *m = msgs[nmsgs - 1];
    size_t len = strlen(m);
    m = realloc(m, len + strlen(text) + 1);
    if (m == NULL) {
        fprintf(stderr, "scan_dump: out of memory\n");
        exit(1);
    }
    strcpy(m + len, text);
    msgs[nmsgs - 1] = m;
}

static int capture(char *text) {
    if (strcmp(text, "Warning") == 0 || strcmp(text, "Error") == 0) {
        if (nmsgs < MAX_MSGS) {
            msgs[nmsgs++] = strdup(text[0] == 'W' ? "MSGW:" : "MSGE:");
        }
        return 0;
    }
    if (strcmp(text, ": ") == 0) {
        return 0; /* the separator piece */
    }
    if (nmsgs == 0) {
        /* a text piece without an opening level word: keep it anyway */
        if (nmsgs < MAX_MSGS) {
            msgs[nmsgs++] = strdup("MSG?:");
        }
    }
    append_piece(text);
    return 0;
}

/* ---------------------------------------------------------------------------
 * input channel: the scanner's YY_INPUT reads through ctx->Disc->io->afread,
 * which freads the FILE* we park in ctx->Ifile.
 */
static int mem_afread(void *channel, char *buf, int bufsize) {
    return (int)fread(buf, 1, (size_t)bufsize, (FILE *)channel);
}
static int mem_putstr(void *channel, const char *str) {
    (void)channel;
    (void)str;
    return 0;
}
static int mem_flush(void *channel) {
    (void)channel;
    return 0;
}

int main(void) {
    static Agiodisc_t iodisc;
    iodisc.afread = mem_afread;
    iodisc.putstr = mem_putstr;
    iodisc.flush = mem_flush;

    Agdisc_t disc;
    memset(&disc, 0, sizeof disc);
    disc.io = &iodisc;

    /* the lexer needs a graph only to own its interned strings */
    Agraph_t *G = agopen("scan_dump", Agdirected, NULL);
    if (G == NULL) {
        fprintf(stderr, "scan_dump: agopen failed\n");
        return 1;
    }

    aagextra_t extra;
    memset(&extra, 0, sizeof extra);
    extra.G = G;
    extra.Disc = &disc;
    extra.Ifile = stdin; /* mem_afread freads it */
    extra.line_num = 1;
    extra.html_nest = 1;

    agseterrf(capture);

    void *scanner = NULL;
    if (aaglex_init_extra(&extra, &scanner) != 0) {
        fprintf(stderr, "scan_dump: aaglex_init_extra failed\n");
        return 1;
    }

    AAGSTYPE lval;
    for (;;) {
        int tok = aaglex(&lval, scanner);
        /* '@' returns scan.l's `EOF` (-1), true end of input returns 0 —
         * both are the end of the parser-visible token stream, which is what
         * the port's sticky Tok::Eof models */
        if (tok <= 0) {
            fputs("EOF", stdout);
            break;
        }
        switch (tok) {
        case T_graph:    fputs("KW:graph", stdout); break;
        case T_digraph:  fputs("KW:digraph", stdout); break;
        case T_node:     fputs("KW:node", stdout); break;
        case T_edge:     fputs("KW:edge", stdout); break;
        case T_subgraph: fputs("KW:subgraph", stdout); break;
        case T_strict:   fputs("KW:strict", stdout); break;
        case T_edgeop:   fputs("EDGEOP", stdout); break;
        case T_atom:     fputs("ATOM:", stdout); dump_text(lval.str); break;
        case T_qatom:    fputs("QATOM:", stdout); dump_text(lval.str); break;
        default:         printf("T%d", tok); break; /* punctuation and '-' */
        }
        fputc(' ', stdout);
    }
    fputc('\n', stdout);

    for (int i = 0; i < nmsgs; i++) {
        /* the tag verbatim, then the escaped text; a trailing newline is
         * part of the message text and shows up as %0A, exactly what the
         * Rust side compares against */
        printf("%.*s", 5, msgs[i]);
        dump_text(msgs[i] + 5);
        fputc('\n', stdout);
        free(msgs[i]);
    }

    aaglex_destroy(scanner);
    agclose(G);
    return 0;
}
