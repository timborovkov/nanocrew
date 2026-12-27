# Lists the windows on the screen in DISPLAY, from the top one down, as JSON. Any program there chooses what its
# windows say, so nothing here may fail because of one: whatever is odd or already gone is left out.
import ctypes, json, sys

MOST, LONGEST = 20, 200

x = ctypes.CDLL('libX11.so.6')
pointer, number = ctypes.c_void_p, ctypes.c_ulong
x.XOpenDisplay.restype = pointer
x.XDefaultRootWindow.argtypes, x.XDefaultRootWindow.restype = [pointer], number
x.XInternAtom.argtypes, x.XInternAtom.restype = [pointer, ctypes.c_char_p, ctypes.c_int], number
x.XFree.argtypes = [pointer]
x.XGetWindowProperty.argtypes = [pointer, number, number, ctypes.c_long, ctypes.c_long, ctypes.c_int, number] + [pointer] * 5
x.XGetGeometry.argtypes = [pointer, number] + [pointer] * 7
x.XTranslateCoordinates.argtypes = [pointer, number, number, ctypes.c_int, ctypes.c_int] + [pointer] * 3

# A window can close while it's looked at, and Xlib would end the program for that...
ignore = ctypes.CFUNCTYPE(ctypes.c_int, pointer, pointer)(lambda display, error: 0)
x.XSetErrorHandler(ignore)

display = x.XOpenDisplay(None)
if not display:
    sys.exit(1)
root = x.XDefaultRootWindow(display)


def atom(name):
    return x.XInternAtom(display, name.encode(), 0)


def read(window, name):
    """What a window says about itself: numbers, or bytes."""
    kind, form, count, left, data = number(), ctypes.c_int(), number(), number(), pointer()
    found = x.XGetWindowProperty(
        display, window, atom(name), 0, 1024, 0, 0, *map(ctypes.byref, (kind, form, count, left, data))
    )
    if found != 0 or not data.value:
        return []
    try:
        if form.value == 32:
            return ctypes.cast(data, ctypes.POINTER(number))[: count.value]
        return ctypes.string_at(data, count.value) if form.value == 8 else []
    finally:
        x.XFree(data)


def text(window, name):
    said = read(window, name)
    return said.decode('utf-8', 'replace') if isinstance(said, bytes) else ''


def place(window):
    of, left, top, border, depth = number(), ctypes.c_int(), ctypes.c_int(), ctypes.c_uint(), ctypes.c_uint()
    width, height, child = ctypes.c_uint(), ctypes.c_uint(), number()
    if not x.XGetGeometry(display, window, *map(ctypes.byref, (of, left, top, width, height, border, depth))):
        return None
    if not x.XTranslateCoordinates(display, window, root, 0, 0, *map(ctypes.byref, (left, top, child))):
        return None
    return {'x': left.value, 'y': top.value, 'width': width.value, 'height': height.value}


parts = {atom('_NET_WM_WINDOW_TYPE_DOCK'), atom('_NET_WM_WINDOW_TYPE_DESKTOP')}
hidden = atom('_NET_WM_STATE_HIDDEN')
active = (list(read(root, '_NET_ACTIVE_WINDOW')) or [0])[0]
windows = []

for window in reversed(read(root, '_NET_CLIENT_LIST_STACKING')):
    if parts & set(read(window, '_NET_WM_WINDOW_TYPE')):
        continue
    at = place(window)
    if not at:
        continue
    title = text(window, '_NET_WM_NAME') or text(window, 'WM_NAME')
    windows.append({
        'title': title[:LONGEST],
        **at,
        'has_keyboard': window == active,
        'minimized': hidden in read(window, '_NET_WM_STATE'),
    })
    if len(windows) == MOST:
        break

print(json.dumps(windows))
