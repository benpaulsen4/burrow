#!/bin/sh
# Gives a window capture from the virtual display the frame GNOME draws:
# rounded corners, a faint outline and a soft shadow on a transparent
# background. Without a compositor, GTK surrounds the window with a 5 px
# frame and square corners; that frame is cropped off first.
#
# Usage: packaging/frame-screenshot.sh CAPTURE.png OUTPUT.png (Burrow: tools/xvfb/app.sh captures)
set -eu

in=$1
out=$2
radius=15
frame=5

w=$(magick "$in" -format "%[fx:w-2*$frame]" info:)
h=$(magick "$in" -format "%[fx:h-2*$frame]" info:)

magick "$in" -crop "${w}x${h}+$frame+$frame" +repage \
    \( -size "${w}x${h}" xc:none -fill white \
        -draw "roundrectangle 0,0,$((w - 1)),$((h - 1)),$radius,$radius" \) \
    -compose CopyOpacity -composite -compose Over \
    -fill none -stroke 'rgba(0,0,6,0.14)' -strokewidth 1 \
    -draw "roundrectangle 0.5,0.5,$((w - 1)).5,$((h - 1)).5,$radius,$radius" \
    \( +clone -background 'rgb(0,0,6)' -shadow 18x3+0+1 \) \
    \( -clone 0 -background 'rgb(0,0,6)' -shadow 28x14+0+6 \) \
    -reverse -background none -layers merge +repage \
    -strip "$out"
