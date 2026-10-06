set pagination off
set confirm off
break _neato_set_aspect
commands
silent
printf "ASPECT bb=(%.4f,%.4f)-(%.4f,%.4f) kind=%d size=(%.4f,%.4f)\n", ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.y, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->drawing->ratio_kind, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->drawing->size.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->drawing->size.y
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
