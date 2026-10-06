set pagination off
set confirm off
break compute_bb
commands
silent
printf "COMPUTE_BB -> UR=(%.4f,%.4f)\n", ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y
bt 2 | head -4
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
