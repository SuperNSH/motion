import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  AnimatedGradient,
  Composition,
  LowerThird,
  Marquee,
  Schema,
  Sequence,
  useCurrentFrame,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 480;

const STYLE: StyleId = "kinetic-broadcast";
const S = stylePresets[STYLE];

const RED = S.palette.accent;
const ON_RED = S.palette.accentInk;
const INK = S.palette.ink;
const DISPLAY = S.typography.displayFamily;
const CHANNEL = "NSH NEWS";
const CLOCK = "18:04";
const LIVE = "LIVE";
const BREAKING = "BREAKING";
const TICKER = [
  "Render queue clears in one pass",
  "Twenty starter templates now ship with the CLI",
  "Captions gain a karaoke mode",
  "Contact sheets now label every frame",
];
const STORIES = [
  { headline: "Frames are pure functions of the frame number", dek: "Every render repeats exactly, on any machine" },
  { headline: "One TSX file, three frame shapes", dek: "16:9, 9:16 and 1:1 from the same composition" },
  { headline: "Check finds clipped text before you render", dek: "Tiny text, blank spans and pops are reported" },
];
const STORY_FRAMES = 150;
const RUNDOWN_WIDTH = 520;
const RUNDOWN_TOP = 200;
const MARGIN = 96;

const newsSchema = Schema.object({
  channel: Schema.string({ maxLength: 20, default: CHANNEL }),
  clock: Schema.string({ maxLength: 8, default: CLOCK }),
});

type Props = ReturnType<typeof newsSchema.parse>;

function Clock(props: { text: string }) {
  return <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: 34, fontWeight: 700, letterSpacing: 2 }}>{props.text}</Text>;
}

function Bug(props: Props) {
  return (
    <View style={{ position: "absolute", left: MARGIN, top: 80, flexDirection: "row", alignItems: "center", gap: 18 }}>
      <View style={{ backgroundColor: RED, paddingLeft: 22, paddingRight: 22, paddingTop: 10, paddingBottom: 10 }}>
        <Text style={{ color: ON_RED, fontFamily: DISPLAY, fontSize: 36, fontWeight: 700, letterSpacing: 2 }}>{props.channel}</Text>
      </View>
      <View style={{ backgroundColor: INK, paddingLeft: 16, paddingRight: 16, paddingTop: 10, paddingBottom: 10 }}>
        <Text style={{ color: S.palette.ground, fontFamily: DISPLAY, fontSize: 30, fontWeight: 700, letterSpacing: 3 }}>{LIVE}</Text>
      </View>
    </View>
  );
}

function RundownItem(props: { index: number; headline: string }) {
  const frame = useCurrentFrame();
  const onAir = () => Math.floor(frame() / STORY_FRAMES) === props.index;
  return (
    <View style={{ flexDirection: "row", gap: 22, opacity: onAir() ? 1 : 0.5 }}>
      <View style={{ width: 6, borderRadius: 3, backgroundColor: onAir() ? RED : S.palette.border }} />
      <View style={{ flexShrink: 1, gap: 8 }}>
        <Text style={{ color: RED, fontFamily: DISPLAY, fontSize: 24, fontWeight: 700, letterSpacing: 3 }}>{`STORY ${props.index + 1}`}</Text>
        <Text style={{ color: INK, fontFamily: S.typography.bodyFamily, fontSize: 30, fontWeight: 600 }}>{props.headline}</Text>
      </View>
    </View>
  );
}

function Rundown(props: { portrait: boolean; width: number }) {
  return (
    <View
      style={{
        position: "absolute",
        top: RUNDOWN_TOP,
        left: props.portrait ? MARGIN : props.width - MARGIN - RUNDOWN_WIDTH,
        width: props.portrait ? props.width - MARGIN * 2 : RUNDOWN_WIDTH,
        gap: 36,
      }}
    >
      {STORIES.map((story, index) => (
        <RundownItem index={index} headline={story.headline} />
      ))}
    </View>
  );
}

function Ticker() {
  const { width } = useVideoConfig();
  return (
    <View style={{ position: "absolute", left: 0, bottom: 0, width, height: 96, flexDirection: "row", alignItems: "center", backgroundColor: S.palette.surface }}>
      <View style={{ width: 280, height: 96, justifyContent: "center", alignItems: "center", backgroundColor: RED }}>
        <Text style={{ color: ON_RED, fontFamily: DISPLAY, fontSize: 34, fontWeight: 700, letterSpacing: 3 }}>{BREAKING}</Text>
      </View>
      <View style={{ flexGrow: 1, height: 96, justifyContent: "center", overflow: "hidden" }}>
        <Marquee items={TICKER} speed={4} size={36} weight={600} />
      </View>
    </View>
  );
}

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const portrait = height > width;
  return (
    <AbsoluteFill style={{ backgroundColor: S.palette.ground }}>
      <AnimatedGradient colors={[S.palette.ground, S.palette.surfaceAlt, S.palette.groundAlt]} speed={0.3} />
      <Bug channel={props.channel} clock={props.clock} />
      <View style={{ position: "absolute", right: MARGIN, top: 80 }}>
        <Clock text={props.clock} />
      </View>
      <Rundown portrait={portrait} width={width} />
      {STORIES.map((story, index) => (
        <Sequence from={index * STORY_FRAMES} durationInFrames={STORY_FRAMES}>
          <LowerThird
            name={story.headline}
            title={story.dek}
            side="left"
            theme={{ accent: RED, foreground: INK }}
            style={{ left: MARGIN, bottom: portrait ? 260 : 170, width: portrait ? width - MARGIN * 2 : width * 0.62 }}
            durationInFrames={STORY_FRAMES}
          />
        </Sequence>
      ))}
      <Ticker />
    </AbsoluteFill>
  );
}

function Styled(props: Props) {
  return (
    <ThemeProvider theme={STYLE}>
      <Video {...props} />
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={newsSchema} component={Styled} />
));
