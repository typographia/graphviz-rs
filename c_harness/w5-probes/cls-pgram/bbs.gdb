set pagination off
set confirm off
set $count = 0
break placeGraph
commands
silent
printf "placeGraph i=%d idx=%d perim=%d nc=%d step=%d\n", i, info->index, info->perim, info->nc, step
if $count == 0
  set $k = 0
  while $k < 6
    printf "bbs[%d] = (%.4f,%.4f)-(%.4f,%.4f)\n", $k, bbs[$k].LL.x, bbs[$k].LL.y, bbs[$k].UR.x, bbs[$k].UR.y
    set $k = $k + 1
  end
  set $count = 1
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/pgram.gv
quit
