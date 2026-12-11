import { mount, Text, View } from "nsh";
import { AbsoluteFill, Animate, Aurora, Composition, QrCode, Schema, useVideoConfig } from "nsh-motion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 360;

const PLUM = "#26112e";
const CORAL = "#ff7a59";
const CREAM = "#fff4e6";
const KICKER = "YOU ARE INVITED";
const WHEN = "WHEN";
const WHERE = "WHERE";
const RSVP = "Scan to RSVP";

const eventSchema = Schema.object({
  name: Schema.string({ minLength: 1, maxLength: 60, default: "Launch night for version one" }),
  date: Schema.string({ maxLength: 40, default: "Sat 14 Feb, 19:00" }),
  place: Schema.string({ maxLength: 60, default: "Harbour Hall, Studio 4" }),
  link: Schema.string({ minLength: 1, maxLength: 120, default: "https://nsh.dev/motion" }),
});

type Props = ReturnType<typeof eventSchema.parse>;

function Detail(props: { label: string; value: string; delay: number; size: number }) {
  return (
    <Animate in="fade-up" inFrames={18} delay={props.delay}>
      <View style={{ gap: 8 }}>
        <Text style={{ color: CORAL, fontSize: 26, fontWeight: 800, letterSpacing: 5 }}>{props.label}</Text>
        <Text style={{ color: CREAM, fontSize: props.size, fontWeight: 600 }}>{props.value}</Text>
      </View>
    </Animate>
  );
}

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const stacked = height > width;
  const square = width === height;
  const pad = Math.round(Math.min(width, height) * 0.08);
  const qr = stacked ? 460 : square ? 200 : 380;
  const cardWidth = qr + 56;
  const gap = square ? 64 : 96;
  const textWidth = stacked ? width - pad * 2 : width - pad * 2 - gap - cardWidth;
  const nameSize = stacked ? 96 : square ? 64 : 120;
  const detailSize = stacked || square ? 40 : 50;
  return (
    <AbsoluteFill style={{ backgroundColor: PLUM }}>
      <Aurora colors={[PLUM, "#5b2a6b", CORAL]} intensity={0.5} />
      <AbsoluteFill style={{ padding: pad, flexDirection: stacked ? "column" : "row", alignItems: "center", justifyContent: "center", gap }}>
        <View style={{ flexShrink: 1, gap: square ? 28 : 44, width: textWidth }}>
          <Animate in="fade-up" inFrames={18}>
            <Text style={{ color: CORAL, fontSize: 30, fontWeight: 800, letterSpacing: 7 }}>{KICKER}</Text>
          </Animate>
          <Animate in="fade-up" inFrames={22} delay={6}>
            <Text style={{ color: CREAM, fontSize: nameSize, fontWeight: 800, letterSpacing: -3 }}>{props.name}</Text>
          </Animate>
          <View style={{ gap: 30 }}>
            <Detail label={WHEN} value={props.date} delay={20} size={detailSize} />
            <Detail label={WHERE} value={props.place} delay={30} size={detailSize} />
          </View>
        </View>
        <Animate in="zoom" inFrames={24} delay={40}>
          <View style={{ alignItems: "center", gap: 24, padding: 28, borderRadius: 36, backgroundColor: CREAM }}>
            <QrCode value={props.link} size={qr} foreground={PLUM} background={CREAM} quietZone={4} />
            <Text style={{ color: PLUM, fontSize: 30, fontWeight: 700 }}>{RSVP}</Text>
          </View>
        </Animate>
      </AbsoluteFill>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={eventSchema} component={Video} />
));
