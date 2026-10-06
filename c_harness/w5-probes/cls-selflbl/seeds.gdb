set pagination off
set confirm off
break postproc.c:318
commands
silent
printf "SEED objpos=(%.5f,%.5f) dim=(%.5f,%.5f)\n", objp->pos.x, objp->pos.y, xlp->sz.x, xlp->sz.y
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/nhg.gv
quit
