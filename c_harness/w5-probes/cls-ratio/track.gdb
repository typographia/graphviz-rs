set pagination off
set confirm off
break scaleBB
commands
silent
python
import gdb
f = gdb.selected_frame()
g = f.read_var("g")
n = gdb.parse_and_eval("agfstnode(g)")
nip = gdb.parse_and_eval("(Agnodeinfo_t*)" + str(int(n["base"]["data"])))
print("AT_SCALEBB first pos=(%.5f,%.5f)" % (float(nip["pos"][0]), float(nip["pos"][1])))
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
print("AT_SPLINE_EDGES1 first pos=(%.5f,%.5f)" % (float(nip["pos"][0]), float(nip["pos"][1])))
end
cont
end
break write_plain
commands
silent
python
import gdb
f = gdb.selected_frame()
g = f.read_var("g")
n = gdb.parse_and_eval("agfstnode(g)")
nip = gdb.parse_and_eval("(Agnodeinfo_t*)" + str(int(n["base"]["data"])))
gi = gdb.parse_and_eval("(Agraphinfo_t*)" + str(int(g["base"]["data"])))
print("AT_WRITE first pos=(%.5f,%.5f) coord=(%.5f,%.5f) bbUR=(%.4f,%.4f)" % (float(nip["pos"][0]), float(nip["pos"][1]), float(nip["coord"]["x"]), float(nip["coord"]["y"]), float(gi["bb"]["UR"]["x"]), float(gi["bb"]["UR"]["y"])))
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
