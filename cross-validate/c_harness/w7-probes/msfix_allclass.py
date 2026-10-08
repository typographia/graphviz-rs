import gdb

LOG = open('/tmp/ms.txt', 'w')
RET = 0x555555554000 + 0x4a280


class DNBP(gdb.Breakpoint):
    def __init__(self):
        super().__init__('*%#x' % RET)
        self.silent = True

    def stop(self):
        v = int(gdb.parse_and_eval('$rax'))
        LOG.write('DN %#x\n' % v)
        LOG.flush()
        return False


class MBP(gdb.Breakpoint):
    def __init__(self, spec, tag):
        super().__init__(spec)
        self.silent = True
        self.tag = tag

    def stop(self):
        try:
            if self.tag == 'calloc':
                sz = int(gdb.parse_and_eval('$rdi')) * int(gdb.parse_and_eval('$rsi'))
            else:
                sz = int(gdb.parse_and_eval('$rdi'))
        except Exception:
            return False
        LOG.write('%s %d\n' % (self.tag, sz))
        LOG.flush()
        return False


class FBP(gdb.Breakpoint):
    def __init__(self):
        super().__init__('free')
        self.silent = True

    def stop(self):
        try:
            p = int(gdb.parse_and_eval('$rdi'))
            if p == 0:
                return False
            cs = int(gdb.parse_and_eval('*(unsigned long*)(%d-8)' % p)) & ~0xf
        except Exception:
            return False
        LOG.write('F %#x %d\n' % (p, cs))
        LOG.flush()
        return False


class MarkBP(gdb.Breakpoint):
    def __init__(self, spec, tag):
        super().__init__(spec)
        self.silent = True
        self.tag = tag

    def stop(self):
        LOG.write('MARK %s\n' % self.tag)
        LOG.flush()
        return False


DNBP()
MarkBP('utils.c:942', 'pce-map-open')
MarkBP('fdpinit.c:96', 'init-loop')
MarkBP('layout.c:394', 'derive-open')
MarkBP('layout.c:439', 'derive-node1')
MarkBP('layout.c:836', 'recursion')
MBP('malloc', 'malloc')
MBP('calloc', 'calloc')
FBP()
