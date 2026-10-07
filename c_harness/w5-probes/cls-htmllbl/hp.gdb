set pagination off
set confirm off
break compassPort
commands
silent
printf "COMPASS bp=(%.5f,%.5f)-(%.5f,%.5f) sides=%d\n", bp->LL.x, bp->LL.y, bp->UR.x, bp->UR.y, sides
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/c_harness/w5-probes/cls-htmllbl/p1.gv
quit
