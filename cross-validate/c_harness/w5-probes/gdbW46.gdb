set pagination off
set confirm off
break _RNvNtNtNtCshIiEypSC7Kb_8graphviz6layout5neato6adjust11run_voronoi
run -Ktwopi -Tplain ngk.gv
python
import gdb
f = gdb.selected_frame()
infos = f.read_var("infos")
iptr = int(infos["data_ptr"])
T = gdb.lookup_type("graphviz::layout::neato::adjust::InfoRow")
P = T.pointer(); sz = T.sizeof
for idx in (24, 23, 32, 20, 26):
    el = gdb.Value(iptr + idx*sz).cast(P).dereference()
    print("W4 %d kind %d nverts %d" % (idx, int(el["poly"]["kind"]), int(el["poly"]["nverts"])))
end
quit
