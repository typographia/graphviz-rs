set pagination off
set confirm off
break _RNvNtCshIiEypSC7Kb_8graphviz5rich6spline14arrow_gen_type
run -Kneato -Tsvg /tmp/randiff2/min3.gv
python
import gdb
f = gdb.selected_frame()
try:
    p = f.read_var("p")
    u = f.read_var("u")
    flag = f.read_var("flag")
    print("MYAGT| p=(%.4g,%.4g) u=(%.4g,%.4g) flag=%d" % (float(p[0]), float(p[1]), float(u[0]), float(u[1]), int(flag)))
except Exception as e:
    print("var err:", e)
    for v in f.arguments():
        print("arg:", v)
end
quit
