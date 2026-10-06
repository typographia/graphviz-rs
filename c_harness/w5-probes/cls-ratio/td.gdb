set pagination off
set confirm off
break translate_drawing
commands
silent
python
import gdb
f = gdb.selected_frame()
g = f.read_var("g")
gi = gdb.parse_and_eval("(Agraphinfo_t*)" + str(int(g["base"]["data"])))
n = gdb.parse_and_eval("agfstnode(g)")
nip = gdb.parse_and_eval("(Agnodeinfo_t*)" + str(int(n["base"]["data"])))
print("TD_ENTER bb=(%.4f,%.4f)-(%.4f,%.4f) A coord=(%.4f,%.4f)" % (float(gi["bb"]["LL"]["x"]), float(gi["bb"]["LL"]["y"]), float(gi["bb"]["UR"]["x"]), float(gi["bb"]["UR"]["y"]), float(nip["coord"]["x"]), float(nip["coord"]["y"])))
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
gi = gdb.parse_and_eval("(Agraphinfo_t*)" + str(int(g["base"]["data"])))
print("WRITE bb=(%.4f,%.4f)-(%.4f,%.4f)" % (float(gi["bb"]["LL"]["x"]), float(gi["bb"]["LL"]["y"]), float(gi["bb"]["UR"]["x"]), float(gi["bb"]["UR"]["y"])))
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
