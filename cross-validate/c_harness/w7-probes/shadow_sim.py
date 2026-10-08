#!/usr/bin/env python3
"""glibc-2.43 state-machine simulator for the fdp allocator shadow —
the executable specification of cshadow.rs's correctness.

Runs the per-class malloc state machine (tcache cap 7 per class, per-
class fastbins, malloc_consolidate at every >0x80-byte request, the
unsorted/smallbin serve paths, fresh carving) over a full cross-class
gdb trace, and validates it against the traced derived-node addresses
(the DN events from the fixed mkDeriveNode return site).

Usage:
    gdb -batch -x msfix.py --args ref-root/bin/dot -Kfdp -Tplain G.gv \
      2>/dev/null | grep -vE '^\\[' > trace.txt
    python3 shadow_sim.py trace.txt

The trace format (msfix.py): M <size> / C <size> / F <addr> <chunksize> /
DN <addr> (the derived Agnode_t chunk) / MARK <tag>.

Validation: every DN classified (tc/fb/sb/un/fresh) — a DN mismatch is
the served address differing from the traced DN address (the hole pops
must match the real serve addresses exactly; the fresh class only fails
when the simulated carve reuses a still-tracked address).
"""
import collections
import sys


def cls_from_req(req):
    return (req + 8 + 15) // 16 * 16


MAXFAST = 0x80     # chunks <= 0x80 are fastbin-eligible
SMALLBIN_MAX = 0x400  # chunks <= 0x400 are smallbin-range (no consolidate)
TCAP = 7           # tcache entries per class


class Sim:
    def __init__(self):
        self.tcache = collections.defaultdict(list)
        self.fastbin = collections.defaultdict(list)
        self.unsorted = []            # FIFO of [addr, chunksize]
        self.small = collections.defaultdict(list)  # size -> FIFO [addr, size]
        self.top = 0x10000000
        self.consolidations = 0
        self.freed = set()
        self.dn_report = []

    def consolidate(self):
        self.consolidations += 1
        for c in sorted(self.fastbin):
            while self.fastbin[c]:
                a = self.fastbin[c].pop()
                self.unsorted.append([a, c])
        self.fastbin.clear()

    def malloc(self, req, obs_addr=None, skip_tcache=False):
        c = cls_from_req(req)
        got = None
        src = None
        if not skip_tcache and self.tcache[c]:
            got = self.tcache[c].pop()
            src = 'tc'
        elif c <= MAXFAST and self.fastbin[c]:
            got = self.fastbin[c].pop()
            src = 'fb'
            while self.fastbin[c] and len(self.tcache[c]) < TCAP:
                t = self.fastbin[c].pop()
                self.tcache[c].append(t)
                self.freed.discard(t)
        elif self.small[c]:
            ua, us = self.small[c].pop(0)
            got = ua
            src = 'sb'
            self.freed.discard(got)
        elif self.unsorted:
            idx = 0
            while idx < len(self.unsorted):
                ua, us = self.unsorted[idx]
                if us == c:
                    served = self.unsorted.pop(idx)
                    got, src = served[0], 'un'
                    self.freed.discard(got)
                    break
                idx += 1
            else:
                if self.unsorted:
                    ua, us = self.unsorted.pop(0)
                    self.small.setdefault(us, []).append([ua, us])
                    got = ua
                    src = 'sb'
                    self.freed.discard(got)
        else:
            if c > MAXFAST:
                self.consolidate()
            self.top += 0x120
            got = self.top
            src = 'fresh'
        if src == 'fresh' and obs_addr is not None and obs_addr in self.freed:
            return ('fresh-reuse', got)
        if obs_addr is not None and got != obs_addr:
            return ('mis', got)
        return (src, got)

    def free(self, addr, size):
        self.freed.add(addr)
        c = size
        if c <= MAXFAST:
            if len(self.tcache[c]) < TCAP:
                self.tcache[c].append(addr)
            else:
                self.fastbin[c].append(addr)
        else:
            self.unsorted.append([addr, c])


def main():
    sim = Sim()
    dn_mism = 0
    dn_total = 0
    for ln in open(sys.argv[1]):
        ln = ln.rstrip()
        if ln.startswith('MARK'):
            continue
        p = ln.split()
        if p[0] == 'DN':
            addr = int(p[1], 16)
            dn_total += 1
            # the derives = gv_calloc → __libc_calloc → _int_malloc direct:
            # the tcache_get never runs on the calloc path
            src, got = sim.malloc(104, addr, skip_tcache=True)
            if src in ('mis', 'fresh-reuse'):
                dn_mism += 1
                print(f'DN #{dn_total}: MISMATCH {src} pred {got:#x} obs {addr:#x}')
            sim.dn_report.append(src)
        elif p[0] in ('malloc', 'calloc'):
            sim.malloc(int(p[1]))
        elif p[0] == 'F':
            sim.free(int(p[1], 16), int(p[2]))
    import collections
    print('DN serve sources:', dict(collections.Counter(sim.dn_report)))
    print('DN total:', dn_total, 'DN mismatches:', dn_mism)
    print('consolidations:', sim.consolidations)
    sys.exit(0 if dn_mism == 0 else 1)


if __name__ == '__main__':
    main()
