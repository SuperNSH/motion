# Storyboard

A storyboard is the beats table drawn as stills. Build it from the composition itself, not from sketches: render
one still per beat, lay them out with `nsh-motion strip`, and fix the composition until every tile reads on its own.

## Steps

1. Render a contact sheet at one tile per second:
   `nsh-motion strip video.tsx -o out/board.png --every 1s --cols 6`.
2. For each beat, find the tile where its words should be readable. If that tile shows text mid-entrance, the beat
   is too short or the entrance too slow.
3. Add `--onion` to see motion paths: three earlier frames are faded into each tile, so a move that doubles back or
   jitters shows as a smear in the wrong direction.
4. Render the key frames at full size with `nsh-motion still` and read every one.
5. Run `nsh-motion check video.tsx` and fix every error before the full render.

## What each tile must answer

- What is the one thing to look at? It is the largest, brightest or most saturated element in the tile.
- Can the text be read at phone size? Scale the tile to 360 points wide; if the body text is gone, it is too small.
- Does the tile still belong to the style? Same ground, ink, accent and type families as the tile before.
- Is anything within 96 points of a 16:9 edge, or 250 points of a 9:16 top or bottom?

## Sheet sizes

| Video length | `--every` | Tiles |
|---|---|---|
| up to 15 s | `500ms` | up to 30 |
| 15 to 60 s | `1s` | 15 to 60 |
| over 60 s | `2s` or `--count 24` | 24 to 40 |

A sheet above 50 megapixels is refused; lower `--scale` or the tile count.

## Shapes

Board each frame shape you ship. A layout that works at 16:9 often stacks badly at 9:16. Scaffold the same template
with `--format 9:16` and `--format 1:1`, or set `WIDTH` and `HEIGHT`, and board each one.
