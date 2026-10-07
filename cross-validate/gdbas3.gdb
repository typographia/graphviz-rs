set pagination off
set confirm off
break neatosplines.c:1117
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/pgram.gv
printf "RK=%d size=(%.2f,%.2f) natbb=(%.3f,%.3f)-(%.3f,%.3f) root=%d\n", ((Agraphinfo_t*)g->base.data)->drawing->ratio_kind, ((Agraphinfo_t*)g->base.data)->drawing->size.x, ((Agraphinfo_t*)g->base.data)->drawing->size.y, GD_bb(g).UR.x, GD_bb(g).UR.y, ((Agraphinfo_t*)g->base.data)->drawing->ratio, GD_rankdir(g)
quit
