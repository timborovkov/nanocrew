# Making and editing videos

Videos are files. Work on copies in `/workspace`, and show the finished one with `show_video`. It has to be an MP4 with H.264, or browsers can't play it, and 25 MB at most.

- To edit something you recorded, get it with `record_screen` and `copy`. Those are 1280x800, without sound.
- To cut, join, speed up or add plain captions, use `ffmpeg`. It takes seconds.
- For titles, animated captions, smooth zooms and other motion, use `hyperframes`. It takes about two to three times as long as the video, so give the command time.
- Delete what's left over once it's done, because videos are large.

## With ffmpeg

Give `-nostdin -v error -y` each time. End each command that makes a video with `-c:v libx264 -crf 23 -pix_fmt yuv420p -movflags +faststart out.mp4`, shown as `$OUT` here:

```sh
OUT="-c:v libx264 -crf 23 -pix_fmt yuv420p -movflags +faststart"

# How long it is
ffprobe -v error -show_entries format=duration:stream=width,height -of default=nw=1 in.mp4

# One picture for each 2 seconds, to find where to cut and to check the result. Each sheet has a minute
rm -f sheet-*.png
ffmpeg -nostdin -v error -y -i in.mp4 -vf "fps=1/2,scale=320:-1,tile=5x6" sheet-%d.png

# Keep 1.5 to 9 seconds
ffmpeg -nostdin -v error -y -ss 1.5 -to 9 -i in.mp4 $OUT cut.mp4

# Whether it has sound. It says "audio" if so
ffprobe -v error -select_streams a -show_entries stream=codec_type -of csv=p=0 in.mp4

# Twice as fast, without sound
ffmpeg -nostdin -v error -y -i in.mp4 -vf "setpts=PTS/2,fps=30" -an $OUT fast.mp4

# Only one part of the picture, larger: width:height:left:top, in the video's own shape
ffmpeg -nostdin -v error -y -i in.mp4 -vf "crop=640:400:300:200,scale=1280:800" $OUT close.mp4

# Join two, without sound, with a crossfade of half a second. offset is the length of the first, less that half second
ffmpeg -nostdin -v error -y -i a.mp4 -i b.mp4 -filter_complex \
    "[0]fps=30,settb=AVTB[a];[1]fps=30,settb=AVTB[b];[a][b]xfade=duration=0.5:offset=3.5" -an $OUT joined.mp4

# The same two for videos that all have sound
ffmpeg -nostdin -v error -y -i loud.mp4 -filter_complex "[0:v]setpts=PTS/2,fps=30;[0:a]atempo=2" $OUT loud-fast.mp4
ffmpeg -nostdin -v error -y -i loud.mp4 -i loud.mp4 -filter_complex \
    "[0:v]fps=30,settb=AVTB[a];[1:v]fps=30,settb=AVTB[b];[a][b]xfade=duration=0.5:offset=3.5;[0:a][1:a]acrossfade=d=0.5" \
    $OUT loud-joined.mp4

# Captions from captions.srt. The commas in the style need their backslashes
ffmpeg -nostdin -v error -y -i in.mp4 \
    -vf "subtitles=captions.srt:force_style=FontName=Inter\,FontSize=16\,BorderStyle=3\,MarginV=20" $OUT captioned.mp4
```

Without `fps` and `settb`, joining fails, because a recording has no steady frame rate. Videos of different sizes need `scale` and `pad` first. For more than two, join the first two and add the next to that.

## With hyperframes

It turns a web page into a video. Make a folder with `index.html` and the clips it uses, then:

```sh
hyperframes lint && hyperframes render --json --quality draft -o draft.mp4
```

Leave out `--quality draft` for the final one. `hyperframes snapshot --at 1,4` makes pictures without a render. This page is a title, then a recording that grows while a caption shows:

```html
<!doctype html>
<html lang="en">
    <head>
        <meta charset="UTF-8" />
        <style>
            @font-face {
                font-family: Inter;
                src: local('Inter');
                font-weight: 100 900;
            }
            * {
                margin: 0;
                box-sizing: border-box;
            }
            body {
                width: 1920px;
                height: 1080px;
                overflow: hidden;
                background: #101418;
                color: #fff;
                font-family: Inter;
            }
            #title {
                position: absolute;
                inset: 0;
                display: grid;
                place-items: center;
                font-size: 110px;
                font-weight: 700;
                animation: rise 0.6s ease-out both;
            }
            #clip {
                position: absolute;
                left: 192px;
                top: 60px;
                width: 1536px;
                height: 960px;
                border-radius: 24px;
                animation: closer 1s 1s ease-in-out both;
            }
            #press {
                position: absolute;
                left: 0;
                right: 0;
                bottom: 90px;
                width: fit-content;
                margin: 0 auto;
                padding: 14px 32px;
                border-radius: 16px;
                background: #000c;
                font-size: 52px;
                font-weight: 700;
                animation: rise 0.4s ease-out both;
            }
            @keyframes rise {
                from {
                    opacity: 0;
                    transform: translateY(40px);
                }
                to {
                    opacity: 1;
                    transform: none;
                }
            }
            @keyframes closer {
                from {
                    transform: none;
                }
                to {
                    transform: scale(1.15);
                }
            }
        </style>
    </head>
    <body>
        <div
            id="root"
            data-composition-id="main"
            data-start="0"
            data-duration="8"
            data-width="1920"
            data-height="1080"
            data-no-timeline
        >
            <div id="title" class="clip" data-start="0" data-duration="2" data-track-index="0">
                Sign in with one click
            </div>
            <video
                id="clip"
                class="clip"
                src="clip.mp4"
                muted
                playsinline
                data-start="2"
                data-duration="6"
                data-track-index="0"
            ></video>
            <div id="press" class="clip" data-start="3" data-duration="3" data-track-index="1">
                Press Continue
            </div>
        </div>
    </body>
</html>
```

- `data-start` and `data-duration` are in seconds, and the root's `data-duration` is the length of the whole video. An animation starts when its element does.
- `data-media-start` on a video skips its beginning.
- Animate with CSS as above, a fixed number of times. Timers and `requestAnimationFrame` don't work, because each picture is drawn by itself.
- Name each font you use in `@font-face` with `local`, as above. `fc-list : family` lists those that are here.
- It's set up not to report to its makers. Don't sign in to it, publish with it or send it feedback.

## Before you show it

You can't watch a video, so look at pictures of it: make sheets as above, look at all of them, and open them on your desktop, if you have one. You can't hear one either, so say so if it has sound. Check that captions fit, are there long enough to read and cover nothing that matters. If you can't look at pictures, say that you didn't see the result.
