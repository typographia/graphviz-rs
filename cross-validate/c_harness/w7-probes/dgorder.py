import gdb
gdb.execute("set pagination off"); gdb.execute("set confirm off")
gdb.execute("break deriveGraph")
gdb.execute("run -Kfdp -Tcanon /tmp/p7n.gv")
for i in range(8):
    try:
        f = gdb.selected_frame()
    except gdb.error:
        break
    if f.name() != "deriveGraph":
        break
    try:
        g = f.read_var("g")
        nm = gdb.parse_and_eval(f"agnameof((Agraph_t*){int(g)})")
        print(f"DG|{nm}")
    except Exception as ex:
        print("ERR", ex)
        break
    gdb.execute("continue")
gdb.execute("kill")
