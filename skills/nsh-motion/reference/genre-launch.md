# Genre: launch and promo

A launch video sells one change. It runs 15 to 45 s, and the product is on screen by the middle of it.

## Start

`nsh-motion init --template product` (device, click, quote, end screen) or `--template pitch` (slides). Pick a
style that matches the brand: `signal-magazine` or `editorial-folio` for a considered tone, `kinetic-broadcast` or
`broadside-poster` for an event, `tactile-candy` for a consumer app.

## Beats for 30 s

| Beat | Seconds | Content | Parts |
|---|---|---|---|
| Hook | 0 to 3 | The pain or the promise in 3 to 6 words | `TitleCard`, `AnimatedText` |
| Reveal | 3 to 8 | Logo or product name | `LogoReveal` |
| Demo | 8 to 20 | The product doing one thing, with a cursor | `BrowserFrame`, `PhoneFrame`, `LaptopFrame`, `Cursor` |
| Proof | 20 to 25 | One number or one quote | `StatCard`, `Counter`, `Testimonial` |
| Ask | 25 to 30 | One action and where to do it | `CallToAction`, `EndScreen`, `QrCode` |

## Craft

- Show the product working, not a screenshot sitting still. A `Cursor` path with one click at a planned frame reads
  as a demo; keep the click at least 20 frames after the frame appears.
- One feature per launch. A second feature is a second video.
- The proof is specific: "40 s per render" or a named customer, never "blazing fast".
- The ask names the place: a URL, an app store or a date. Put it on screen for at least 2 s.
- Music cuts on the reveal and the ask. Load the track with `<Audio>` and find beats with `useBeats`.

## Checks

- Frame 0 already shows the hook text.
- The demo frame is readable at phone size: UI text inside the device frame at least 24 points at 1920 by 1080.
- The last frame holds the ask with nothing still entering.
