set pagination off
set confirm off
break scaleBB
commands
silent
python
import gdb
f = gdb.selected_frame()
g = f.read_var("g")
agnode = gdb.parse_and_eval("(Agnode_t * (*)(Agraph_t *, char *, int))agnode")
n = agnode(g, "A", 0)
nip = gdb.parse_and_eval("(Agnodeinfo_t *)" + str(int(n["data"])))
print("SCALEBB A pos=(%.4f,%.4f)" % (nip["pos"][0], nip["pos"][1]))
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
agnode = gdb.parse_and_eval("(Agnode_t * (*)(Agraph_t *, char *, int))agnode")
n = agnode(g, "A", 0)
nip = gdb.parse_and_eval("(Agnodeinfo_t *)" + str(int(n["data"])))
gi = gdb.parse_and_eval("(Agraphinfo_t *)" + str(int(g["data"])))
print("WRITE A pos=(%.4f,%.4f) coord=(%.4f,%.4f) bbUR=(%.4f,%.4f)" % (nip["pos"][0], nip["pos"][1], nip["coord"]["x"], nip["coord"]["y"], gi["bb"]["UR"]["x"], gi["bb"]["UR"]["y"]))
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
