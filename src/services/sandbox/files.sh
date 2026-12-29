# Works on files in a nano's /workspace. Runs inside its container as:
#
#     sh -c "$(cat files.sh)" sh ACTION FOLDER NAME LIMIT TOKEN
#
# The nano can swap any part of a path for a symlink at any moment. So each folder is entered first
# and checked after, and each file is opened first and checked after: what was checked is what's used.
set -fu
umask 022
export LC_ALL=C

action=$1 folder=$2 name=./$3 limit=$4
temporary=./.nanocrew-$5

NOT_FOUND=40 OUTSIDE=41 IN_THE_WAY=42 TOO_BIG=43 INCOMPLETE=44 CHANGED=45

check_inside() {
    case $1/ in
        /workspace/*) ;;
        *) exit $OUTSIDE ;;
    esac
}

cd -P /workspace 2>/dev/null || exit $NOT_FOUND
IFS=/

for part in $folder; do
    case $action in
        write | program | add | clear) mkdir "./$part" 2>/dev/null ;;
    esac

    cd -P "./$part" 2>/dev/null || exit $NOT_FOUND
    check_inside "$(pwd -P)"
done

unset IFS

case $action in
    list)
        find . -mindepth 1 -maxdepth 1 ! -name '.nanocrew-*' -printf '%Y\t%s\t%f\0' 2>/dev/null |
            head -z -n "$limit"
        ;;
    search)
        # What to look for comes as input, so nothing in it can be an option. Neither follows symlinks.
        if command -v rg >/dev/null; then
            rg --no-config --line-number --no-heading --with-filename --color never --sort path --max-columns 300 \
                --max-columns-preview --file - . 2>&1
        else
            grep --recursive --line-number --binary-files=without-match --extended-regexp --exclude='.*' \
                --exclude-dir='.?*' --file=- . 2>&1 | cut -c 1-300
        fi | head -n "$limit"
        ;;
    read)
        [ -f "$name" ] || exit $NOT_FOUND
        exec 3<"$name"
        check_inside "$(readlink /proc/self/fd/3)"
        size=$(stat -L -c %s /proc/self/fd/3)
        [ "$size" -le "$limit" ] || exit $TOO_BIG
        echo "$size"
        exec head -c "$size" <&3
        ;;
    lines)
        # Some lines out of a file of any size. The limit is the first of them, how many, and the most bytes.
        [ -f "$name" ] || exit $NOT_FOUND
        exec 3<"$name"
        check_inside "$(readlink /proc/self/fd/3)"
        first=${limit%% *} rest=${limit#* }
        tail -n "+$first" <&3 | head -n "${rest% *}" | head -c "${rest#* }"
        ;;
    copy)
        # Like `read`, for a copy that has to be whole.
        [ -f "$name" ] || exit $NOT_FOUND
        exec 3<"$name"
        check_inside "$(readlink /proc/self/fd/3)"
        before=$(stat -L -c '%s %y' /proc/self/fd/3)
        size=${before%% *}
        [ "$size" -le "$limit" ] || exit $TOO_BIG
        echo "$size"
        head -c "$size" <&3
        [ "$(stat -L -c '%s %y' /proc/self/fd/3)" = "$before" ] || exit $CHANGED
        ;;
    write | program | add)
        trap 'rm -f "$temporary"' EXIT
        trap 'exit $INCOMPLETE' TERM
        # `-C` refuses to open anything that's already there, symlinks included.
        set -C
        exec 3>"$temporary"
        set +C
        check_inside "$(readlink /proc/self/fd/3)"
        cat >&3
        [ "$(stat -L -c %s /proc/self/fd/3)" = "$limit" ] || exit $INCOMPLETE

        # Renaming replaces a symlink rather than following it.
        if [ "$action" != add ]; then
            if [ "$action" = program ] || { [ -f "$name" ] && [ -x "$name" ]; }; then
                chmod +x /proc/self/fd/3
            fi

            mv -fT "$temporary" "$name" 2>/dev/null || exit $IN_THE_WAY
        else
            ln -T "$temporary" "$name" 2>/dev/null || exit $IN_THE_WAY
        fi
        ;;
    clear)
        rm -rf "$name" 2>/dev/null || exit $INCOMPLETE
        ;;
    delete)
        [ -e "$name" ] || [ -L "$name" ] || exit $NOT_FOUND
        rm -rf "$name" 2>/dev/null || exit $INCOMPLETE
        ;;
esac
