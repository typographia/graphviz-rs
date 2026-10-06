set pagination off
set confirm off
break scaleBB
commands
silent
printf "SCALEBB xf=%.6f yf=%.6f in=(%.4f,%.4f) caller:\n", xf, yf, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y
bt 3 | sed -n '1,4p'
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
