# Fonts and remote media

Fonts and media are named in TSX and read before the first frame is painted. A family is looked up in the app's `fonts/` folder, then among the fonts installed on this machine, then on Google Fonts when the render has `--allow-network`. Files that are not local are downloaded once into a content cache.

## Exports of `fonts.ts`

| Export | Signature | Use |
|---|---|---|
| `loadFont` | `(family: string, options?: FontOptions) => string` | Registers the family and returns its name for `fontFamily`. The frame waits until the font is registered. |
| `useFont` | `(family: string, options?: FontOptions) => () => string` | The same registration as an accessor, read inside JSX. |
| `loadFontFile` | `(src: string) => () => string` | Registers a font file (an app path, an `asset:/` URL or a remote URL) and returns an accessor of its family name. |
| `FontOptions` | `{ weights?: number[]; italic?: boolean }` | `weights` defaults to `[400]`. `italic` defaults to false; when true, the italic faces register as well as the upright ones. Google Fonts takes the weights; a local family registers every file it has. |

## Bundled families

These families draw on every machine without a file in `fonts/` and without the network. Their licences are in
`crates/nsh-render/fonts/`.

| Family | Weights | Used by |
|---|---|---|
| `Inter` | 400, 600, 700 | The default for text without a `fontFamily` |
| `Newsreader` | 400, 400 italic, 600 | `fontFamily: "serif"`; display type in `editorial-folio`, `atelier-bloom`, `signal-magazine` |
| `Oswald` | 700 | Condensed display type in `broadside-poster` and `kinetic-broadcast` |
| `Space Grotesk` | 500, 700 | Display and body type in `risograph-cobalt`, `neobrutal-zine`, `drafting-vellum`, `tactile-candy` |

A weight between two bundled faces draws with the heavier face at or below it, or the lightest face when the
weight is below all of them. A family with the same name in `fonts/` takes precedence over the bundled one.

## Lookup order

1. `fonts/` next to the app: every `.ttf` or `.otf` whose family name is the requested one.
2. Installed fonts: files in the system font folders whose family name is the requested one. Their path depends on the machine, so renders that use them do too.
3. Google Fonts, only with `--allow-network`: the CSS API for the weights (and, with `italic`, the italic styles), then each TrueType file. The API answers with one whole-family file per weight and style.

A family found nowhere fails the render with the family and the places it looked.

## Remote sources

`--allow-network` on `render`, `still`, `frames`, `strip`, `check`, `bench`, `preview`, `batch`, `timeline`, `inspect`, `compositions` and `audio analyze|at` lets `http://` and `https://` sources of `<Img>`, `<Video>`, `<Audio>`, `<AnimatedImage>`, `useAudioData` and kit file reads download. Without it a remote source fails the render with `remote media needs --allow-network: <url>`.

- Each URL downloads once into `.nsh-motion/cache/media/<blake3 of the URL>.<ext>`. `NSH_MOTION_CACHE` names the cache directory instead. The extension comes from the file's first bytes, then its content type, then the URL path.
- `<AnimatedImage>` checks the path of a URL, before any `?` or `#`, for `.gif`, `.webp` or `.apng`. A URL whose path has no such extension is refused.
- Limits: 512 MB per file, 60 s connect and per-read timeouts, 60 s for a host name to resolve, 5 redirects, retries twice on a 5xx or a timeout. An https address that redirects to http is refused.
- Private, loopback, link-local, multicast and reserved addresses are refused unless `--allow-private-network` is also given.
- The User-Agent is `nsh-motion/<version>`. No referer and no cookies are sent.
- Concurrent requests for one URL share one download. The file is written atomically.

| Command | Does |
|---|---|
| `nsh-motion fonts list [dir]` | Prints each font's family and path in `fonts/` (or `dir`). |
| `nsh-motion fonts add <family> [--weights 400,700] [--italic] [--dir fonts]` | Downloads the Google Font's TrueType files into `fonts/` and prints the licence page. `--italic` also downloads the italic faces. |
| `nsh-motion cache info` | Prints the media folder, its file count and size. |
| `nsh-motion cache clear` | Deletes the downloaded files. |

## Example

The composition in `examples/features/remote.tsx` registers the vendored Inter weights by name, reads a font file with `loadFontFile`, and reads `useFont` inside JSX. It renders offline.

```tsx
import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, loadFont, useFont } from "nsh-motion";

function Scene() {
  const family = loadFont("Inter", { weights: [400, 600, 700] });
  const headline = useFont("Inter", { weights: [700] });
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <Text style={{ fontFamily: headline(), fontSize: 160, fontWeight: 700 }}>Fonts by name</Text>
      <Text style={{ fontFamily: family, fontSize: 40, fontWeight: 400 }}>Registered before the first frame</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="title" width={1920} height={1080} fps={30} durationInFrames={60} component={Scene} />);
```

A remote image needs the flag, and a URL names the file:

```tsx
import { mount } from "nsh";
import { AbsoluteFill, Composition, Img } from "nsh-motion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Img src="https://example.com/logo.png" style={{ width: 320, height: 180 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="logo" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
```

## Limits

- Fonts and kit file reads are answered before the frame that asks for them is painted. A font that cannot be registered, or a file that cannot be read, fails the render.
- Local fonts register every matching file. `weights` and `italic` choose only what Google Fonts downloads.
- The policy is the process's. Every render of one process answers to the flags it was started with.
- Proxy variables (`HTTPS_PROXY`, `ALL_PROXY` and the like) are ignored: the address check must see the address the connection uses.
- The address check resolves the host before connecting. A host that changes its address between the check and the connection is not caught.
- Installed fonts are read from the system font folders. Files in TrueType collections (`.ttc`) are not read.
- A `.ttf` or `.otf` file in `fonts/` that the font parser rejects fails the render and names the file.
- The live preview window (`preview` without `--video`) registers no fonts and downloads nothing: `loadFont` and `useFont` return the family name there. A `fonts/` family shows its fallback in the window, while a render draws it. `preview --video` renders the file and shows the registered fonts and downloaded media.
