import gdb, os
gdb.execute("set pagination off"); gdb.execute("set confirm off")
gdb.execute("break mkDeriveNode")
gdb.execute(f"run -Kfdp -Tplain {os.environ.get('GVF')}")
gdb.execute("delete breakpoints")
for i in range(40):
    try:
        f = gdb.selected_frame()
    except gdb.error:
        break
    if f.name() != "mkDeriveNode":
        break
    try:
        dn = f.read_var("dn")
        nm = f.read_var("name")
        print(f"DN|{nm}|{hex(int(dn))}")
    except Exception as e:
        print("ERR", e)
        break
    gdb.execute("continue")
gdb.execute("kill")
