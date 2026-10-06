set pagination off
set confirm off
break xlabels.c:565
commands
silent
python
import gdb
f = gdb.selected_frame()
n = int(f.read_var("n_objs"))
objs = f.read_var("objs")
ot = gdb.lookup_type("object_t")
op = int(objs)
fo = {fl.name: (fl.bitpos//8, fl.type) for fl in ot.fields()}
for i in range(n):
    o = op + i*ot.sizeof
    def rd(name):
        off, t = fo[name]
        v = gdb.Value(o+off).cast(t.pointer()).dereference()
        if str(t) == "pointf":
            return (float(v["x"]), float(v["y"]))
        return int(v)
    pos = rd("pos"); sz = rd("sz"); lbl = rd("lbl")
    if lbl:
        xt = gdb.lookup_type("xlabel_t")
        xf = {fl.name: (fl.bitpos//8, fl.type) for fl in xt.fields()}
        lsz = gdb.Value(lbl+xf["sz"][0]).cast(xf["sz"][1].pointer()).dereference()
        print("OBJ %d pos=(%.5f,%.5f) sz=(%.5f,%.5f) lblsz=(%.5f,%.5f)" % (i, pos[0], pos[1], sz[0], sz[1], float(lsz["x"]), float(lsz["y"])))
    else:
        print("OBJ %d pos=(%.5f,%.5f) sz=(%.5f,%.5f) lbl=0" % (i, pos[0], pos[1], sz[0], sz[1]))
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/nhg.gv
quit
