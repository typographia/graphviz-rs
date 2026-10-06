set pagination off
set confirm off
break _neato_set_aspect
commands
silent
printf "ENTER bb=(%.4f,%.4f)-(%.4f,%.4f)\n", ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.y, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y
cont
end
break scaleBB
commands
silent
printf "SCALEBB xf=%.6f yf=%.6f in=(%.4f,%.4f)\n", xf, yf, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y
cont
end
break write_plain
commands
silent
printf "WRITE bb=(%.4f,%.4f)-(%.4f,%.4f)\n", ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.y, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/trapeziumlr.gv
quit
