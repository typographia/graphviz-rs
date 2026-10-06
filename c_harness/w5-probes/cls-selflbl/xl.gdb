set pagination off
set confirm off
break updateBB
commands
silent
printf "CUPD lbl pos=(%.5f,%.5f) dim=(%.5f,%.5f) txt=%s\n", lp->pos.x, lp->pos.y, lp->dimen.x, lp->dimen.y, lp->text
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/cross-validate/corpus/nhg.gv
quit
