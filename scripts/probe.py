import sys, time, subprocess
sys.argv = [sys.argv[0], *sys.argv[1:]]
source = open("scripts/smoke_test.py").read().rsplit("\nmain()", 1)[0]
exec(compile(source, "smoke", "exec"))
Path(sys.argv[2]).mkdir(exist_ok=True)

def focus():
    class Info(ctypes.Structure):
        _fields_ = [("size", ctypes.c_ulong), ("flags", ctypes.c_ulong)] + [
            (n, ctypes.c_void_p) for n in "active focus capture menu move caret".split()
        ] + [("rect", ctypes.c_long * 4)]
    info = Info(); info.size = ctypes.sizeof(Info)
    user32.GetGUIThreadInfo(0, ctypes.byref(info))
    kind = ctypes.create_unicode_buffer(100)
    if info.focus: user32.GetClassNameW(ctypes.c_void_p(info.focus), kind, 100)
    return kind.value

app = subprocess.Popen([sys.argv[1], "--hidden"])
time.sleep(10)
for turn in range(24):
    delay = [0, 50, 100, 250][turn % 4]
    before = len(notes())
    start = time.perf_counter()
    press(CTRL, SHIFT, SPACE)
    seen = []
    while time.perf_counter() - start < 5 and not in_front(): time.sleep(0.001)
    front = (time.perf_counter() - start) * 1000
    ok = in_front()
    if not ok:
        print(turn, "NOT IN FRONT"); explain(); 
        press(CTRL, SHIFT, SPACE); time.sleep(1); print("second press in front:", in_front())
        press(ESCAPE); time.sleep(1); continue
    time.sleep(delay / 1000)
    first = focus()
    write("abcdefghijkl")
    after = focus()
    time.sleep(1.2)
    now = notes()
    print(turn, f"delay={delay} front={front:.0f}ms focus={first!r}->{after!r} saved={now[before:]}", flush=True)
    press(ESCAPE)
    time.sleep(0.8)
    if visible(): print("   still visible after Esc", focus()); explain(); user32.keybd_event
app.kill()
