set pagination off
set confirm off
break neatosplines.c:1032
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/pgram.gv
printf "RK=%d size=(%.2f,%.2f) natbb=(%.3f,%.3f)-(%.3f,%.3f) rk=%d flip=%d\n", ((Agraphinfo_t*)g->base.data)->drawing->ratio_kind, ((Agraphinfo_t*)g->base.data)->drawing->size.x, ((Agraphinfo_t*)g->base.data)->drawing->size.y, ((Agraphinfo_t*)g->base.data)->bb.LL.x, ((Agraphinfo_t*)g->base.data)->bb.LL.y, ((Agraphinfo_t*)g->base.data)->bb.UR.x, ((Agraphinfo_t*)g->base.data)->bb.UR.y, GD_rankdir(g), GD_flip(g)
quit
