set pagination off
set confirm off
break voronoi
run -Ktwopi -Tplain ngk.gv
python
import gdb
T = gdb.lookup_type("Info_t"); sz = T.sizeof
ordinal = 0
def dump():
    global ordinal
    ni = gdb.parse_and_eval("nodeInfo")
    ns = int(gdb.parse_and_eval("nsites"))
    base = int(ni)
    fl = []
    for i in range(ns):
        el = gdb.Value(base + i*sz).cast(T.pointer()).dereference()
        if int(el["overlaps"]) != 0:
            c = el["site"]["coord"]
            fl.append("%d:(%.17g,%.17g)" % (i, float(c["x"]), float(c["y"])))
    print("VORD %d flags %d [%s]" % (ordinal, len(fl), " ".join(fl)))
    ordinal += 1
dump()
gdb.execute("continue")
dump()
end
quit
