#!/bin/sh
# Starts what a nano's desktop is made of, on the screen in DISPLAY. What runs already is left alone.
export XDG_CURRENT_DESKTOP=XFCE XDG_RUNTIME_DIR="$HOME/.desktop" BROWSER=/usr/local/lib/nanocrew/link
export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
mkdir -p -m 700 "$XDG_RUNTIME_DIR" "$HOME/.config"
cd /workspace || exit

# Its files are what's on the desktop, and where programs open and save...
[ -e "$HOME/.config/user-dirs.dirs" ] || cat >"$HOME/.config/user-dirs.dirs" <<'END'
XDG_DESKTOP_DIR="/workspace"
XDG_DOCUMENTS_DIR="/workspace"
XDG_DOWNLOAD_DIR="/workspace"
END

if ! dbus-send --session --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.GetId >/dev/null 2>&1; then
    rm -f "$XDG_RUNTIME_DIR/bus"
    dbus-daemon --session --fork --nopidfile --address="$DBUS_SESSION_BUS_ADDRESS" >/dev/null 2>&1 </dev/null
fi

for program in xfsettingsd xfwm4 xfdesktop xfce4-panel; do
    pgrep -x -u nano "$program" >/dev/null || { setsid "$program" >/dev/null 2>&1 </dev/null & }
done
