set pagination off
set confirm off
break neatosplines.c:1121
commands
silent
python
import gdb
f = gdb.selected_frame()
n = f.read_var("n")
nip = gdb.parse_and_eval("(Agnodeinfo_t*)" + str(int(n["base"]["data"])))
print("WRAPPER_TAIL pos=(%.5f,%.5f) coord=(%.5f,%.5f)" % (float(nip["pos"][0]), float(nip["pos"][1]), float(nip["coord"]["x"]), float(nip["coord"]["y"])))
end
cont
end
break spline_edges1
commands
silent
python
import gdb
f = gdb.selected_frame()
g = f.read_var("g")
n = gdb.parse_and_eval("agfstnode(g)")
nip = gdb.parse_and_eval("(Agnodeinfo_t*)" + str(int(n["base"]["data"])))
print("SPLINE1 first coord=(%.5f,%.5f)" % (float(nip["coord"]["x"]), float(nip["coord"]["y"])))
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
