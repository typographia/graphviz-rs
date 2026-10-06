set pagination off
set confirm off
break translate_drawing
commands
silent
python
import gdb
f = gdb.selected_frame()
g = f.read_var("g")
minx=1e30; maxx=-1e30; miny=1e30; maxy=-1e30
n = gdb.parse_and_eval("agfstnode(g)")
while int(n):
    nip = gdb.parse_and_eval("(Agnodeinfo_t*)" + str(int(n["base"]["data"])))
    x = float(nip["coord"]["x"]); y = float(nip["coord"]["y"])
    minx=min(minx,x); maxx=max(maxx,x); miny=min(miny,y); maxy=max(maxy,y)
    n = gdb.parse_and_eval("agnxtnode(g, " + str(int(n)) + ")")
print("TD_EXTENT nodes=(%.4f,%.4f)-(%.4f,%.4f)" % (minx,miny,maxx,maxy))
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
