# Data and automation

Props are checked by a schema before the first frame. One data file renders one video per row. Every command has a
`--json` form for scripts, `doctor` checks the toolchain, and `mcp` serves the commands to an agent over stdio.

## Schema

`Schema` describes the props of a composition. Pass it as `schema` on `Composition` or `Still`. The merged props
(`defaultProps`, then `--props` or a batch row) are checked against it. A failing value ends the render with the field
path and the rule: `props.size must be between 10 and 400, got 1000`. A missing field takes its `default`; a field with
no default must be given unless it is `Schema.optional`. A `null` counts as missing, so it takes the default or
leaves an optional field out. Keys the schema does not name pass through unchanged.

| Export | Signature | Notes |
|---|---|---|
| `Schema` | `Schema.object(fields, options?)`, `Schema.string(options?)`, `Schema.textarea(options?)`, `Schema.number(options?)`, `Schema.boolean(options?)`, `Schema.enum(values, options?)`, `Schema.color(options?)`, `Schema.array(item, options?)`, `Schema.optional(inner)` | The only value export. Each call returns a schema value; `Schema.object` takes an object of them. |
| `SchemaType` | type `SchemaType<T, Optional>` | A schema value: `parse(value, path?)` and `describe()`. |
| `ObjectFields` | type | The `fields` argument of `Schema.object`. |
| `SchemaValue` | type `SchemaValue<F>` | The props type a `Schema.object` parses to. |

Options, all optional:

- every kind: `default` (checked when the schema is built) and `description` (kept for `compositions --json`).
- `string`: `minLength`, `maxLength`, counted in UTF-16 code units. `multiline: true` or `rows` (a whole number, at
  least 1) makes the studio edit it in a text area of that many rows. `Schema.textarea(options)` is `Schema.string`
  with `multiline: true`.
- `number`: `min` and `max` (inclusive), `integer`. Only finite numbers pass.
- `boolean`: `true` or `false` only.
- `enum`: `values` is a non-empty list of distinct strings.
- `color`: a hex color (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`), `transparent`, a CSS named color such as
  `tomato` (case-insensitive), or one of `rgb()`, `rgba()`, `hsl()`, `hsla()`, `oklab()`, `oklch()` and
  `color-mix(in <space> [<hue method> hue]?, <color> <percent>?, <color> <percent>?)`, the forms the renderer paints.
  The value is trimmed first. `color-mix` takes `srgb`, `srgb-linear`, `xyz`, `xyz-d65`, `xyz-d50`, `oklab`,
  `oklch` or `hsl`; a hue method (`shorter`, `longer`, `increasing`, `decreasing`) only for `oklch` and `hsl`.
  Refused: `lab()`, `lch()`, `hwb()`, `color()`, `none` components, `rgb(1 2)` and `#12345`.
- `array`: `minItems`, `maxItems`; each element is checked by the item schema.
- `optional(inner)`: the inner schema must not have a `default`; an absent field stays absent.

The example in `examples/features/data.tsx` uses every kind. The fixture below is the smaller version the tests use.

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Schema } from "nsh-motion";

const card = Schema.object({
  title: Schema.string({ maxLength: 40, default: "Untitled" }),
  hue: Schema.number({ min: 0, max: 360, default: 200 }),
  size: Schema.number({ min: 10, max: 400, integer: true, default: 120 }),
  visible: Schema.boolean({ default: true }),
  tone: Schema.enum(["light", "dark"], { default: "dark" }),
  accent: Schema.color({ default: "#38bdf8" }),
  tags: Schema.array(Schema.string(), { maxItems: 4, default: [] }),
  note: Schema.optional(Schema.string()),
});

function Scene(props: { size: number; accent: string; visible: boolean }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {props.visible ? <View style={{ width: props.size, height: props.size, backgroundColor: props.accent }} /> : null}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="data" width={320} height={240} fps={30} durationInFrames={2} component={Scene} schema={card} />
));
```

An out-of-range `hue` ends the render with a message such as:

```text
nsh-motion: ERR_MOTION_COMPOSITION: Composition "data": props.hue must be between 0 and 360, got 400
```

## Batch

`nsh-motion batch ENTRY --data rows.jsonl -o "out/{id}.mp4" [--skip-existing] [--keep-going] [--composition ID] [--scale N] [--json]`

- `--data` reads `.jsonl` (one object per line), `.json` (an array of objects) or `.csv` (a header row). Each row's
  fields are the props of one video.
- `id` names the file. Letters and digits in any script are kept; other characters become `_`, and leading dots are
  dropped. A name that is a Windows device name (`CON`, `NUL`, `COM1`) gets a leading `_`. Without an `id`, the
  row's 1-based position is used. `{index}` in the name is that position. Placeholders belong in the file name, not in
  a directory. Two rows that map to one file, letter case ignored, stop the batch before anything renders.
- Every row starts its own engine and renders the whole composition. Rows share no frames or cache.
- The batch stops at the first failed row, and the rows after it are reported as not run. `--keep-going` renders the
  rest. `--skip-existing` leaves out a row whose video already exists.
- Exit status: 0 when every row rendered or was skipped, 1 when a row failed, 130 when interrupted.
- CSV: a bare cell `true` or `false` is a boolean, a bare number is a number, and a quoted cell stays text. An empty
  bare cell leaves the field out, so its default applies. A CSV cell cannot hold an array or an object, so
  `Schema.array` and `Schema.object` fields need a `.jsonl` or `.json` data file.

## JSON output

`--json` on `render`, `still`, `frames`, `compositions`, `inspect`, `batch` and `doctor` prints one JSON object
per line to stdout. A render prints `{"type":"progress"}` lines about every 5% of its frames, then one
`{"type":"result","command":...}`. A batch prints one `{"type":"row","id","status","output"}` line per row, then its
result. A failure prints `{"type":"error","code":"ERR_MOTION_…","message":…}` and exits 1. A failed batch or `doctor`
run prints its `result` line, then the `error` line last. Other messages go to stderr.

## Doctor

`nsh-motion doctor [--json]` checks `ffmpeg` and `ffprobe`, the encoders `libx264`, `libx265`, `libvpx-vp9`,
`prores_ks` and `gif`, the platform's native encoder, the fonts, a GPU adapter, the painter count, the speech engines (`speech`) and the transcribers (`transcribe`). A failed check
exits 1. A missing GPU adapter is a warning: CPU compositions still render. The native encoder is listed by platform,
not probed; on Linux the GStreamer plugins are not probed.

## MCP

`nsh-motion mcp` serves JSON-RPC 2.0 on stdin and stdout, one message per line. It answers `initialize`, `ping`,
`tools/list` and `tools/call`. The tools are `compositions`, `still`, `render`, `strip` (with optional `onion`),
`check`, `diff`, `inspect` (layout, scene tree, texts and tracks at a frame), `doctor` and `skill` (`skill` takes an
optional `area` such as `data`). Paths are resolved from the working directory and must stay inside it, so `../x.png`
is refused. A notification gets no reply. A failed tool returns `isError: true` with the message.

## Limits

- Batch renders rows one after another, each in a new engine.
- The schema checks the values it is given. It does not check how the composition uses them.
- `compositions --json` reports the schema description, not the values a row would get after defaults.
