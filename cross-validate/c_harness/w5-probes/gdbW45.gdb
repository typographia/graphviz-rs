set pagination off
set confirm off
break _RNvNtNtNtCshIiEypSC7Kb_8graphviz6layout5neato6adjust11run_voronoi
run -Ktwopi -Tplain ngk.gv
python
import gdb, struct
f = gdb.selected_frame()
infos = f.read_var("infos")
iptr, iln = int(infos["data_ptr"]), int(infos["length"])
T = gdb.lookup_type("graphviz::layout::neato::adjust::InfoRow")
P = T.pointer(); sz = T.sizeof
for idx in (24, 23, 32, 20):
    el = gdb.Value(iptr + idx*sz).cast(P).dereference()
    pv = el["poly"]["verts"]
    nv = int(el["poly"]["nverts"])
    vptr = int(pv["buf"]["inner"]["ptr"]["pointer"]["pointer"])
    raw = gdb.selected_inferior().read_memory(vptr, 16*nv).tobytes()
    print("W4%d origin %s corner %s nverts %d" % (idx, el["poly"]["origin"], el["poly"]["corner"], nv))
    if idx == 24:
        print("W424 polyverts", ",".join("%.12g" % p for p in struct.unpack("<%dd" % (2*nv), raw)))
end
quit
