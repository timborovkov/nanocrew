# Puts the files of a nano's old computer into its workspace. Runs inside its new container as:
#
#     sh -c "$(cat bring.sh)" sh ACTION
#
# They're unpacked in a hidden folder, and only moved into place once all of them are there.
set -u
umask 022
export LC_ALL=C

staging=./.nanocrew-before

INCOMPLETE=44 NO_TAR=45

discard() {
    [ -e "$staging" ] || [ -L "$staging" ] || return 0
    # Without extra privileges, not even root gets past a folder that nobody may write to.
    chmod -R u+rwX "$staging" 2>/dev/null
    rm -rf "$staging"
}

# Fails if there's already something with that name, and then changes nothing.
move() {
    mv -nT "$1" "$2" 2>/dev/null
    [ ! -e "$1" ] && [ ! -L "$1" ]
}

# Everything goes in, or nothing does.
move_all() {
    set --

    for entry in "$staging"/* "$staging"/.[!.]* "$staging"/..?*; do
        [ -e "$entry" ] || [ -L "$entry" ] || continue

        if move "$entry" "./${entry##*/}"; then
            set -- "$@" "${entry##*/}"
        else
            for name in "$@"; do
                move "./$name" "$staging/$name" || exit $INCOMPLETE
            done

            return 1
        fi
    done
}

cd -P /workspace 2>/dev/null || exit $INCOMPLETE

case $1 in
    unpack)
        command -v tar >/dev/null || exit $NO_TAR
        discard
        mkdir "$staging" || exit $INCOMPLETE
        tar -xof - -C "$staging" 2>/dev/null || exit $INCOMPLETE
        # Left over from saves that were cut off.
        rm -rf "$staging"/.nanocrew-*
        ;;
    settle)
        chmod u+rwx "$staging" || exit $INCOMPLETE

        if [ -z "$(ls -A "$staging")" ]; then
            discard
            exit
        fi

        if [ -z "$(ls -A | grep -v '^\.nanocrew-')" ] && move_all; then
            discard
            exit
        fi

        folder=files-from-before count=1

        while ! move "$staging" "./$folder"; do
            [ -e "$staging" ] && [ "$count" -lt 1000 ] || exit $INCOMPLETE
            count=$((count + 1))
            folder=files-from-before-$count
        done

        echo "$folder"
        ;;
    discard)
        discard
        ;;
esac
