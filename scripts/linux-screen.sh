#!/bin/sh
# Shows the application on Linux without a desktop: builds it in the toolchain
# container, runs it on a screen that only exists in memory, and plays a script
# over it. It tells how the interface is drawn and answers the keyboard and the
# mouse of X11, and nothing of a real desktop: no window manager, no Wayland, no
# graphics card, no input method.
#
# Usage: scripts/linux-screen.sh <script> <output folder> [home folder]
#
# The script holds one command a line: wait SECONDS, shot NAME, key CHORD,
# type TEXT, click X Y, dblclick X Y, rightclick X Y, middleclick X Y,
# drag X Y X Y, press X Y, release X Y, wheelup X Y NOTCHES, wheeldown X Y NOTCHES. The home folder, copied, is that of the application: only ever
# give it invented files.
set -eu

# Inside the container.
if [ "${1:-}" = --play ]; then
    export HOME=/tmp/home DISPLAY=:99 ZED_ALLOW_EMULATED_GPU=1
    export KRB5CCNAME=FILE:/tmp/no-ticket LANG="${LANG:-en_US.UTF-8}"
    mkdir -p "$HOME"
    [ ! -d /screen/home ] || cp -R /screen/home/. "$HOME"
    CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 \
        cargo build --locked --package sgkterm-app >/tmp/build.log 2>&1 || {
        grep -E -A8 '^error' /tmp/build.log | head -60
        exit 1
    }
    Xvfb :99 -screen 0 1200x760x24 -nolisten tcp >/tmp/screen.log 2>&1 &
    sleep 2
    "$CARGO_TARGET_DIR/debug/sgkterm" >/tmp/application.log 2>&1 &
    application=$!
    sleep 8
    move() { xdotool mousemove --sync "$1" "$2"; sleep 0.2; }
    while read -r command first second third fourth; do
        case $command in
        '' | '#'*) ;;
        wait) sleep "$first" ;;
        shot)
            import -window root "/screen/out/$first.png"
            echo "shot $first"
            ;;
        key) xdotool key --clearmodifiers "$first" ;;
        type) xdotool type --delay 40 "$first${second:+ $second}${third:+ $third}${fourth:+ $fourth}" ;;
        click) move "$first" "$second" && xdotool click 1 ;;
        dblclick) move "$first" "$second" && xdotool click --repeat 2 --delay 80 1 ;;
        rightclick) move "$first" "$second" && xdotool click 3 ;;
        middleclick) move "$first" "$second" && xdotool click 2 ;;
        press) move "$first" "$second" && xdotool mousedown 1 ;;
        release) move "$first" "$second" && xdotool mouseup 1 ;;
        wheelup) move "$first" "$second" && xdotool click --repeat "$third" --delay 60 4 ;;
        wheeldown) move "$first" "$second" && xdotool click --repeat "$third" --delay 60 5 ;;
        drag)
            move "$first" "$second" && xdotool mousedown 1
            move "$third" "$fourth" && xdotool mouseup 1
            ;;
        *)
            echo "error: unknown command $command" >&2
            exit 2
            ;;
        esac
        sleep 0.5
    done </screen/script
    if kill -0 "$application" 2>/dev/null; then
        echo "the application is still running"
        kill "$application"
    else
        echo "the application stopped on its own"
    fi
    grep -E -i 'error|warn|panic' /tmp/application.log | sort | uniq -c | head -20 || true
    exit 0
fi

[ $# -ge 2 ] || {
    echo "usage: $0 <script> <output folder> [home folder]" >&2
    exit 2
}
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script=$(CDPATH='' cd -- "$(dirname -- "$1")" && pwd)/$(basename -- "$1")
mkdir -p "$2"
out=$(CDPATH='' cd -- "$2" && pwd)
"$root/scripts/in-docker.sh" true
docker tag sgkterm-dev sgkterm-dev:local
docker build --quiet --tag sgkterm-screen --file "$root/tools/screen.Dockerfile" "$root/tools" >/dev/null
set -- ${3:+--volume "$(CDPATH='' cd -- "$3" && pwd):/screen/home:ro"}
exec docker run --rm "$@" \
    --volume "$root:/work" \
    --volume "$script:/screen/script:ro" \
    --volume "$out:/screen/out" \
    --env CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" \
    --env LANG="${LANG:-en_US.UTF-8}" \
    --env LIBGSSAPI_PREFIX= \
    --volume sgkterm-cargo-registry:/usr/local/cargo/registry \
    --volume sgkterm-cargo-git:/usr/local/cargo/git \
    --volume sgkterm-target:/target \
    sgkterm-screen sh /work/scripts/linux-screen.sh --play
