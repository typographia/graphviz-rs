set pagination off
set confirm off
break translate_drawing
commands
silent
printf "== translate_drawing bb=(%.5f,%.5f)-(%.5f,%.5f)\n", ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.y, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y
cont
end
break addXLabels
commands
silent
printf "== addXLabels bb=(%.5f,%.5f)-(%.5f,%.5f)\n", ((Agraphinfo_t*)(((Agobj_t*)(gp))->data))->bb.LL.x, ((Agraphinfo_t*)(((Agobj_t*)(gp))->data))->bb.LL.y, ((Agraphinfo_t*)(((Agobj_t*)(gp))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(gp))->data))->bb.UR.y
cont
end
break updateBB
commands
silent
printf "== updateBB bb=(%.5f,%.5f)-(%.5f,%.5f) lbl pos=(%.5f,%.5f) dim=(%.5f,%.5f) txt=%s\n", ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.y, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y, lp->pos.x, lp->pos.y, lp->dimen.x, lp->dimen.y, lp->text
cont
end
break write_plain
commands
silent
printf "== write_plain bb=(%.5f,%.5f)-(%.5f,%.5f)\n", ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.LL.y, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.x, ((Agraphinfo_t*)(((Agobj_t*)(g))->data))->bb.UR.y
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/c_harness/w5-probes/cls-multiedge/c0.gv
quit
