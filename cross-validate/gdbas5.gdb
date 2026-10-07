set pagination off
set confirm off
break neatosplines.c:1041
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/pgram.gv
printf "RK=%d size=(%.2f,%.2f) n=%d\n", ((Agraphinfo_t*)g->base.data)->drawing->ratio_kind, ((Agraphinfo_t*)g->base.data)->drawing->size.x, ((Agraphinfo_t*)g->base.data)->drawing->size.y, nv
quit
