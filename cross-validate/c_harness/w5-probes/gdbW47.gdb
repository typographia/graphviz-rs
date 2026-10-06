set pagination off
set confirm off
break _RNvNtNtNtCshIiEypSC7Kb_8graphviz6layout5neato6adjust11run_voronoi
run -Ktwopi -Tplain ngk.gv
python
import gdb
T = gdb.lookup_type("graphviz::layout::neato::adjust::InfoRow"); sz = T.sizeof
ordinal = 0
def dump():
    global ordinal
    f = gdb.selected_frame()
    infos = f.read_var("infos")
    base = int(infos["data_ptr"]); ns = int(infos["length"])
    fl = []
    for i in range(ns):
        el = gdb.Value(base + i*sz).cast(T.pointer()).dereference()
        if int(el["overlaps"]) != 0:
            c = el["site"]["coord"]
            fl.append("%d:(%.17g,%.17g)" % (i, float(c["__0"]), float(c["__1"])))
    print("VORD %d flags %d [%s]" % (ordinal, len(fl), " ".join(fl)))
    ordinal += 1
dump()
gdb.execute("continue")
dump()
end
quit
