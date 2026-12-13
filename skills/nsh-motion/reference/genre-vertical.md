# Genre: vertical social clips

Reels, TikTok and Shorts are 1080 by 1920, watched with the sound off, and decided in the first second.

## Start

Scaffold with `--format 9:16`: `social`, `listicle`, `quiz`, `lyrics`, `captions` and `countdown` all
restack for it. Loud styles fit the feed: `neobrutal-zine`, `tactile-candy`, `kinetic-broadcast`,
`broadside-poster`.

## Frame

| Zone | Inset at 1080 by 1920 | Covered by |
|---|---|---|
| Top | 14%, 269 points | Account name, status bar |
| Bottom | 22%, 422 points | Caption, buttons, the app's progress bar |
| Left and right | 7%, 76 points | Like, comment and share buttons on the right |

`<SafeArea format="reels">` applies these insets; put every text element inside it.

## Craft

- Words on frame 0. The first frame is the thumbnail in many feeds; make it a headline, not a logo.
- Burn in captions. Most viewers play without sound: `<Captions>` with `mode="karaoke"` or `"pill"`, 2 lines at
  most, 64 to 84 points.
- One line of text at a time, 4 to 6 words, 72 to 120 points.
- Change something every 1.5 to 3 s: a new line, a cut, a zoom. A static frame for over 3 s loses the viewer.
- Keep the length to 15 to 30 s; loop cleanly by matching the last frame to the first when the story allows.
- The ask is a gesture the app supports: "Save this", "Follow for part 2". Hold it for at least 2 s.

## Checks

- Render frame 0 and look at it scaled to 360 by 640. The hook must read.
- Run `check`; text under 2% of the frame height (38 points) is `MOTION_W005`.
- Board the clip with `strip --every 500ms` and confirm no tile is a pause longer than 3 s.
