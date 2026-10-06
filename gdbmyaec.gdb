set pagination off
set confirm off
break spline.rs:1142
run -Kneato -Tsvg /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/custom/custom-selfloop.gv
printf "ARGS| pw=%.4g as=%.4g startp=%d endp=%d eflag=%d\n", penwidth, arrowsize, startp, endp, eflag
python
import gdb
f = gdb.selected_frame()
ps = f.read_var("ps")
base = int(ps["data_ptr"])
dp = gdb.lookup_type("double").pointer()
for i in range(7):
    x = float(gdb.Value(base + 16*i).cast(dp).dereference())
    y = float(gdb.Value(base + 16*i + 8).cast(dp).dereference())
    print("MYPS| (%.4g,%.4g)" % (x, y))
end
quit
