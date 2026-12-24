#!/usr/bin/python3 -I
"""Says where to open a link, because a browser on the desktop could be watched by any program there."""

import ctypes
import sys
import unicodedata

CLOSE = 2
MAX_LENGTH = 300

# These take up room, or none, and show nothing. Unicode counts them as letters and symbols.
BLANK = '\u115f\u1160\u2800\u3164\uffa0'
FROM_THE_RIGHT = ('R', 'AL', 'AN')


def spelled_out(address):
    """An address with nothing in it that hides, or that changes the order of what's around it."""

    def shows(character):
        return (
            character.isprintable()
            and character not in BLANK
            and not unicodedata.category(character).startswith('M')
            and unicodedata.bidirectional(character) not in FROM_THE_RIGHT
        )

    text = ''.join(character if shows(character) else f'<U+{ord(character):04X}>' for character in address)

    return text if len(text) <= MAX_LENGTH else text[:MAX_LENGTH] + '…'


def main():
    gtk = ctypes.CDLL('libgtk-3.so.0')
    gtk.gtk_message_dialog_new.restype = ctypes.c_void_p
    gtk.gtk_init(None, None)
    window = ctypes.c_void_p(gtk.gtk_message_dialog_new(None, 0, 0, CLOSE, b'%s', 'Links don’t open here'.encode()))
    about = 'To open it, switch to the browser in Nanocrew.\n\n' + spelled_out(' '.join(sys.argv[1:]))
    gtk.gtk_message_dialog_format_secondary_text(window, b'%s', about.encode())
    gtk.gtk_window_set_title(window, b'Link')
    gtk.gtk_dialog_run(window)


if __name__ == '__main__':
    main()
