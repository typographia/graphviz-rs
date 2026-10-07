set pagination off
set confirm off
break neato_set_aspect
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/pgram.gv
printf "NAT bb=(%.4f,%.4f)-(%.4f,%.4f)\n", ((Agraphinfo_t*)g->base.data)->bb.LL.x, ((Agraphinfo_t*)g->base.data)->bb.LL.y, ((Agraphinfo_t*)g->base.data)->bb.UR.x, ((Agraphinfo_t*)g->base.data)->bb.UR.y
finish
printf "POST bb=(%.4f,%.4f)-(%.4f,%.4f)\n", ((Agraphinfo_t*)g->base.data)->bb.LL.x, ((Agraphinfo_t*)g->base.data)->bb.LL.y, ((Agraphinfo_t*)g->base.data)->bb.UR.x, ((Agraphinfo_t*)g->base.data)->bb.UR.y
quit
