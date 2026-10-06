set pagination off
set confirm off
break neato_set_aspect
commands
silent
printf "ASPECT_CALL enter\n"
python
import gdb
f = gdb.selected_frame()
g = f.read_var("g")
n = gdb.parse_and_eval("agfstnode(g)")
nip = gdb.parse_and_eval("(Agnodeinfo_t*)" + str(int(n["base"]["data"])))
print("  enter first coord=(%.5f,%.5f) pos=(%.5f,%.5f)" % (float(nip["coord"]["x"]), float(nip["coord"]["y"]), float(nip["pos"][0]), float(nip["pos"][1])))
end
finish
python
import gdb
f = gdb.selected_frame()
g = gdb.parse_and_eval("g")
try:
    n = gdb.parse_and_eval("agfstnode(g)")
    nip = gdb.parse_and_eval("(Agnodeinfo_t*)" + str(int(n["base"]["data"])))
    print("  exit  first coord=(%.5f,%.5f) pos=(%.5f,%.5f)" % (float(nip["coord"]["x"]), float(nip["coord"]["y"]), float(nip["pos"][0]), float(nip["pos"][1])))
except Exception as e:
    print("  exit dump failed:", e)
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
