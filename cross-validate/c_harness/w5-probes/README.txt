W5 neato probe assets (the session's gdb + byte-probe instruments)

gdb scripts (ref-root/debug binaries):
  gdbC7/gdbW47   — nodeInfo overlaps flags at voronoi#1 entry (the W4 kind hunt)
  gdbW45/gdbW46  — the W4 poly kind/verts dumps
  gdber7         — C post-checkStart ND_pos (ER solver hunt)
  gdbdij         — C Dij dump attempt
  gdbmy3/gdbmy4  — my post-init_layout coords (the ER init verification)

byte probes (run: dot -Kneato -T{plain,svg} FILE):
  recA/recB/recC/recE/rec1 — record-port dyna/compass matrix (field-sides)
  ob1/ob2                  — obstacle bend + the reversed-orientation twin
  t1..t4                   — the -Tdot attach-rows crash class
  kindprobe/A..E           — the polyOverlap kind table (pin12's legs)

er-stress-trace.txt — the post-fix MAJOR iteration trace (matches the
  oracle's -v sequence to six digits)
sweep-305-worktree.log / sweep-325-shared.log — the session's final
  sweep_formats tallies (run from cross-validate/; see the module notes
  on the W4 sweep rewrite)
