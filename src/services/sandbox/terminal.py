import base64, fcntl, os, pty, selectors, signal, struct, sys, termios, time

# Little is on its way at once, so Ctrl+C soon stops a program that says a lot.
PART, WINDOW, MOST = 64 * 1024, 256 * 1024, 4 * 1024 * 1024
ENDED = 10


def resize(terminal, size):
    columns, rows = (int(part) for part in size.split("x"))
    fcntl.ioctl(terminal, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))


def members(session):
    for entry in os.listdir("/proc"):
        if entry.isdigit():
            try:
                with open(f"/proc/{entry}/stat") as stat:
                    # The name before it can hold anything, also a bracket...
                    if int(stat.read().rpartition(")")[2].split()[3]) == session:
                        yield int(entry)
            except (OSError, IndexError, ValueError):
                pass


def end(session):
    for signals, pause in ((signal.SIGHUP, 20), (signal.SIGKILL, 5)):
        for process in members(session):
            try:
                os.kill(process, signals)
            except OSError:
                pass
        for _ in range(pause):
            try:
                os.waitpid(session, os.WNOHANG)
            except OSError:
                pass
            if not any(True for _ in members(session)):
                return
            time.sleep(0.1)


size, command = sys.argv[1:3]
shell, terminal = pty.fork()
if shell == 0:
    resize(0, size)
    # What's typed would stay in the home folder, which everything here can read...
    os.environ.update(TERM="xterm-256color", COLORTERM="truecolor", SHELL="/bin/bash", HISTFILE="/dev/null")
    # A login shell would forget where the nano's own programs are...
    os.execvp("bash", ["bash", "-c", command] if command else ["bash", "-i"])

os.set_blocking(terminal, False)
ready = selectors.DefaultSelector()
ready.register(0, selectors.EVENT_READ)
room, waiting, typed = WINDOW, b"", b""
heard = time.monotonic()
over = None

try:
    while time.monotonic() - heard < 100:
        wanted = (selectors.EVENT_READ if room > 0 else 0) | (selectors.EVENT_WRITE if typed else 0)
        if terminal in ready.get_map():
            ready.unregister(terminal)
        if wanted:
            ready.register(terminal, wanted)
        events = ready.select(0.2 if over else 1)

        # Something it left in the background can keep the terminal open...
        if over is None and os.waitid(os.P_PID, shell, os.WEXITED | os.WNOHANG | os.WNOWAIT):
            over = time.monotonic()
        if over and room > 0 and (not events or time.monotonic() - over > 2):
            sys.exit(ENDED)

        for key, can in events:
            if key.fd == 0:
                more = os.read(0, 65536)
                if not more:
                    sys.exit()
                heard = time.monotonic()
                *lines, waiting = (waiting + more).split(b"\n")
                for line in lines:
                    if not line:
                        room += PART
                    elif line.startswith(b"="):
                        resize(terminal, line[1:].decode())
                    elif line != b"-":
                        typed += base64.b64decode(line)
                if len(typed) > MOST:
                    sys.exit()
                continue
            try:
                if can & selectors.EVENT_WRITE:
                    typed = typed[os.write(terminal, typed[:4096]) :]
                if can & selectors.EVENT_READ:
                    shown = os.read(terminal, 16384)
                    room -= len(shown)
                    print(base64.b64encode(shown).decode(), flush=True)
            except BlockingIOError:
                pass
            except OSError:
                # Nobody has the other end any more...
                sys.exit(ENDED)
finally:
    os.close(terminal)
    end(shell)
