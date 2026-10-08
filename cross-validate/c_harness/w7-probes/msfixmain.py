import gdb
gdb.execute('set pagination off')
gdb.execute('set confirm off')
gdb.execute('break main')
gdb.execute('run')
gdb.execute('delete 1')
gdb.execute('source /tmp/msfix.py')
gdb.execute('continue')
