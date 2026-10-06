set pagination off
set confirm off
break stress.c:924
run -Kneato -v -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/ER.gv
printf "Dij[:12]: "
set $i = 0
while $i < 12
  printf "%g ", Dij[$i]
  set $i = $i + 1
end
printf "\n"
quit
