set pagination off
set confirm off
break neato_set_aspect
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/pgram.gv
printf "ENTRY RK=%d size=(%.2f,%.2f) natbb=(%.3f,%.3f)-(%.3f,%.3f)\n", ((Agraphinfo_t*)g->base.data)->drawing->ratio_kind, ((Agraphinfo_t*)g->base.data)->drawing->size.x, ((Agraphinfo_t*)g->base.data)->drawing->size.y, ((Agraphinfo_t*)g->base.data)->bb.LL.x, ((Agraphinfo_t*)g->base.data)->bb.LL.y, ((Agraphinfo_t*)g->base.data)->bb.UR.x, ((Agraphinfo_t*)g->base.data)->bb.UR.y
quit
