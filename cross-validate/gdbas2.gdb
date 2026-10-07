set pagination off
set confirm off
break neato_set_aspect
run -Kneato -Tplain /home/nzinfo/src.svg/graphviz-rs/cross-validate/corpus/pgram.gv
printf "RK=%d size=(%.2f,%.2f) natbb=(%.3f,%.3f)-(%.3f,%.3f)\n", GD_drawing(g)->ratio_kind, GD_drawing(g)->size.x, GD_drawing(g)->size.y, GD_bb(g).UR.x, GD_bb(g).UR.y
printf "rk_low=%d flip=%d\n", GD_rankdir(g), GD_flip(g)
quit
