import gdb, os
gdb.execute("set pagination off"); gdb.execute("set confirm off")
gdb.execute("break mkDeriveNode")
gdb.execute(f"run -Kfdp -Tplain {os.environ.get('GVF')}")
for i in range(60):
    try:
        f = gdb.selected_frame()
    except gdb.error:
        break
    if f.name() != "mkDeriveNode":
        break
    nm = str(f.read_var("name"))
    gdb.execute("finish")
    rax = int(gdb.parse_and_eval("$rax"))
    print(f"DN|{nm}|{hex(rax)}")
    try:
        gdb.execute("continue")
    except gdb.error:
        break
gdb.execute("kill")
