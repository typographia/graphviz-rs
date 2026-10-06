set pagination off
set confirm off
break neatosplines.c:1119
commands
silent
printf "POST-ASPECT A pos=(%.4f,%.4f)\n", ((Agnodeinfo_t*)(((Agobj_t*)(n))->data))->pos[0], ((Agnodeinfo_t*)(((Agobj_t*)(n))->data))->pos[1]
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
