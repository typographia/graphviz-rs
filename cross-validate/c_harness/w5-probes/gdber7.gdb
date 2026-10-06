set pagination off
set confirm off
break majorization
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/ER.gv
next
set $g = (Agraph_t*)0x5555556f1a90
set $n = (Agnode_t*)agfstnode($g)
set $i = 0
while $i < 12
  printf "CINIT| %s (%.17g,%.17g)\n", agnameof($n), ((Agnodeinfo_t*)$n->base.data)->pos[0], ((Agnodeinfo_t*)$n->base.data)->pos[1]
  set $n = (Agnode_t*)agnxtnode($g, $n)
  set $i = $i + 1
end
quit
