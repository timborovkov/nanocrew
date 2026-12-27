# Reads the screen and has ffmpeg make a video of it in a folder, until there's a file `stop` in it or there's
# too much. A signal wouldn't do: ffmpeg only gets to it with the next picture, and leaves the video broken.
#
# ffmpeg can't do this itself: it waits forever for a screen that shares no memory with programs, and ours
# doesn't, because every user could read that. See `SCREEN` in screen.rs.
import collections, ctypes, os, subprocess, sys, time

RATE = 12
MOST_FRAMES = 300 * RATE
# Nobody wants to watch a nano think, so this is all that stays of a pause.
PAUSE = 2 * RATE
MOST_TIME = 1200
FOLDER = sys.argv[1]
ARROW = """\
#
##
#o#
#oo#
#ooo#
#oooo#
#ooooo#
#oooooo#
#ooooooo#
#oooooooo#
#ooooo#####
#oo#oo#
#o# #oo#
##  #oo#
#    #oo#
     #oo#
      ##""".splitlines()


class Image(ctypes.Structure):
    _fields_ = [(name, ctypes.c_int) for name in ("width", "height", "xoffset", "format")] + [
        ("data", ctypes.c_void_p)
    ]


x = ctypes.CDLL("libX11.so.6")
x.XOpenDisplay.restype = ctypes.c_void_p
x.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
x.XDefaultRootWindow.restype = ctypes.c_ulong
x.XDisplayWidth.argtypes = x.XDisplayHeight.argtypes = [ctypes.c_void_p, ctypes.c_int]
x.XGetImage.restype = ctypes.POINTER(Image)
x.XGetImage.argtypes = [ctypes.c_void_p, ctypes.c_ulong, *[ctypes.c_int] * 2, *[ctypes.c_uint] * 2, ctypes.c_ulong, ctypes.c_int]
x.XDestroyImage.argtypes = [ctypes.c_void_p]
x.XQueryPointer.argtypes = [ctypes.c_void_p, ctypes.c_ulong, *[ctypes.c_void_p] * 7]
screen = x.XOpenDisplay(None) or sys.exit("no screen")
root = x.XDefaultRootWindow(screen)
width, height = x.XDisplayWidth(screen, 0), x.XDisplayHeight(screen, 0)


def pointer():
    numbers = (ctypes.c_long * 7)()
    at = [ctypes.addressof(numbers) + 8 * place for place in range(7)]
    x.XQueryPointer(screen, root, *at)
    return [ctypes.c_int.from_address(at[place]).value for place in (2, 3)]


def look(with_pointer):
    image = x.XGetImage(screen, root, 0, 0, width, height, 0xFFFFFFFF, 2)
    if not image:
        sys.exit("no picture")
    picture = ctypes.string_at(image.contents.data, width * height * 4)
    x.XDestroyImage(image)
    if not with_pointer:
        return picture
    picture = bytearray(picture)
    left, top = pointer()
    for y, row in enumerate(ARROW, top):
        for column, dot in enumerate(row, left):
            if dot != " " and 0 <= column < width and 0 <= y < height:
                place = (y * width + column) * 4
                picture[place : place + 3] = b"\0\0\0" if dot == "#" else b"\xff\xff\xff"
    return bytes(picture)


# Matroska can still be read when its end is missing.
video = subprocess.Popen(
    f"""ffmpeg -nostdin -loglevel error -y -f rawvideo -pix_fmt bgr0 -video_size {width}x{height}
    -framerate {RATE} -i - -fs 23000000 -c:v libx264 -preset veryfast -tune zerolatency -crf 26 -maxrate 1500k
    -bufsize 3000k -pix_fmt yuv420p -g 60 -threads 2 -flush_packets 1 {FOLDER}/raw.mkv""".split(),
    stdin=subprocess.PIPE,
)
began = time.monotonic()
tick = still = written = 0
# A text cursor blinks between two pictures, which is a pause all the same.
seen = collections.deque(maxlen=3)
last = None

try:
    while video.poll() is None and written < MOST_FRAMES and time.monotonic() - began < MOST_TIME:
        if os.path.exists(f"{FOLDER}/stop"):
            break

        picture = look(sys.argv[2] == "pointer")
        now = int((time.monotonic() - began) * RATE) + 1
        # As often as it was there, if this can't keep up...
        times, tick = min(now - tick, RATE), now

        if picture in seen:
            wanted = min(times, max(PAUSE - still, 0)) or int(picture != last)
            still += times
        else:
            seen.append(picture)
            wanted, still = times, 0

        for _ in range(min(wanted, MOST_FRAMES - written)):
            video.stdin.write(picture)
            written += 1

        if wanted:
            video.stdin.flush()
            last = picture

        time.sleep(max(began + tick / RATE - time.monotonic(), 0))

    video.stdin.close()
except BrokenPipeError:
    pass

video.wait()
