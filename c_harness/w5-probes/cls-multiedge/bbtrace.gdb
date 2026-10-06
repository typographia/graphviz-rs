set pagination off
set confirm off
break update_bb_bz
commands
silent
if cp[1].y > bb->UR.y || cp[2].y > bb->UR.y || cp[0].y > bb->UR.y || cp[3].y > bb->UR.y
  printf "GROW bb=(%.5f,%.5f)-(%.5f,%.5f) cp=[(%.5f,%.5f)(%.5f,%.5f)(%.5f,%.5f)(%.5f,%.5f)]\n", bb->LL.x, bb->LL.y, bb->UR.x, bb->UR.y, cp[0].x, cp[0].y, cp[1].x, cp[1].y, cp[2].x, cp[2].y, cp[3].x, cp[3].y
end
cont
end
run -Kneato -Tplain /home/nzinfo/worktrees/w5-neato/c_harness/w5-probes/cls-multiedge/c0.gv
quit
