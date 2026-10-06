set pagination off
set confirm off
break _RNvNtNtNtCshIiEypSC7Kb_8graphviz6layout5neato6stress11init_layout
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/ER.gv
finish
python
import gdb
f = gdb.selected_frame()
dc = f.read_var("d_coords")
A = int(dc["data_ptr"])
dp = gdb.lookup_type("double").pointer()
vals = [float(gdb.Value(A + 8*i).cast(dp).dereference()) for i in range(24)]
print("MYINIT| raw24:", " ".join("%.6g" % v for v in vals))
end
quit
