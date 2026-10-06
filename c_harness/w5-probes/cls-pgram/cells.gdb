set pagination off
set confirm off
break placeGraph
commands
silent
if i == 0
  set $k = 0
  while $k < info->nc
    printf "CCELL %d %d\n", (int)info->cells[$k].x, (int)info->cells[$k].y
    set $k = $k + 1
  end
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/pgram.gv
quit
