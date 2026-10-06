set pagination off
set confirm off
break _RNvNtNtNtCshIiEypSC7Kb_8graphviz6layout5neato6stress11init_layout
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/ER.gv
finish
python
import gdb
f = gdb.selected_frame()
dc = f.read_var("d_coords")
outer = int(dc["data_ptr"])
ulp = gdb.lookup_type("unsigned long").pointer()
dp = gdb.lookup_type("double").pointer()
for d in range(2):
    inner = int(gdb.Value(outer + d*3 + 2).cast(ulp).dereference())
    row = [float(gdb.Value(inner + 8*i).cast(dp).dereference()) for i in range(12)]
    print("MYINIT| axis %d %s" % (d, " ".join("%.17g" % v for v in row)))
end
quit
