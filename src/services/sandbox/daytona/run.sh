# Runs the script beside it on a machine at Daytona, whose API can't stream. Output is left in numbered
# parts that Nanocrew fetches and that are deleted after, and input arrives the same way.
# Only a few parts wait at a time, so nothing big has to fit on the disk.
echo $$ > pid
mkfifo input errors

take_input() {
    part=0
    while :; do
        if [ -e "in.$part" ]; then
            cat "in.$part" || exit
            rm "in.$part"
            part=$((part + 1))
        elif [ -e in.end ]; then
            exit
        else
            sleep 0.05
        fi
    done
}

leave_output() {
    part=0
    while dd of=out.tmp bs=65536 count=64 iflag=fullblock 2>/dev/null && [ -s out.tmp ]; do
        mv out.tmp "out.$part"
        part=$((part + 1))
        while [ -e "out.$((part - 4))" ]; do sleep 0.05; done
    done
}

take_input > input &
taking=$!
{ head -c 4096 > err; cat > /dev/null; } < errors &
{
    sh script < input 2> errors
    echo $? > code
    kill $taking 2>/dev/null
} | leave_output
wait
: > done
