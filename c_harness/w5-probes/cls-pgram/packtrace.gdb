set pagination off
set confirm off
break pack.c:923
commands
silent
printf "== polyGraphs done ng=%d\n", ng
set $k = 0
while $k < ng
  printf "places[%d] = (%.5f,%.5f)\n", $k, places[$k].x, places[$k].y
  set $k = $k + 1
end
cont
end
break placeGraph
commands
silent
printf "placeGraph i=%d idx=%d step=%d margin=%u nc=%d\n", i, info->index, step, margin, info->nc
cont
end
break pack.c:875
commands
silent
printf "== sorted:"
set $k = 0
while $k < ng
  printf " [%d]", sinfo[$k]->index
  set $k = $k + 1
end
printf "\n"
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/pgram.gv
quit
