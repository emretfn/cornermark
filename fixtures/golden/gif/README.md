# GIF output

What `GifConverter` (Swift) makes of synthetic videos. Each case in `conversions.json` names a pattern, a size, the
frame times and the video's end in 1/600 s, and the options (`fps` already clamped to 1…50, `maxPixel`). The video
is H.264 written by AVAssetWriter from these pictures (BGRA, top row first):

- `blocks`: frame `i` is filled with colour `i % 6` of red (230,40,40), green (40,180,60), blue (40,80,220),
  yellow (240,200,40), purple (150,60,190), white (240,240,240), with a black (16,16,16) block of a quarter of the
  width and height in quadrant `q = i % 4` (0 top-left, 1 top-right, 2 bottom-right, 3 bottom-left), starting an
  eighth of the width and height into that quadrant (integer division).
- `gradient`: red `x*255/(w-1)`, green `y*255/(h-1)`, blue `(i*40) % 256`.

Written: the converter's report (size, frames, duration = the sum of the delays), whether the file has a global
palette, its loop count (NETSCAPE2.0; 0 is forever), and per frame the graphic control extension (`delay` in
hundredths, `disposal`, `transparent`), the image descriptor (`rect` x, y, w, h, `localPalette`, `paletteSize`,
`interlaced`), and for `blocks` the nearest pattern colour at the centre of each quadrant (top-left, top-right,
bottom-right, bottom-left) of the frame ImageIO composes. For `gradient`, `meanError` is the mean difference per
colour channel (to a tenth) between GIF frame n and the video frame it shows (the last one at or before n / fps, as
AVAssetReader decodes it): what the palette loses. The H.264 file and the GIF bytes are not stored: neither is the
same on every machine. The palette size depends on the colours H.264 leaves, so a port should match it only in kind
(a local table of at most 256 entries per frame).
