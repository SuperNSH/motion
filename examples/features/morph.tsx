import { mount, Text, View, type JSX, type ViewStyle } from "nsh";
import {
  Composition,
  CountFlip,
  CrossMorph,
  DeviceShowcase,
  FocusBox,
  Flip,
  LogoGrid,
  MagicMove,
  Marker,
  Parallax,
  Scrolly,
  Sequence,
  TextMorph,
  Ticker,
  useCurrentFrame,
  ZoomTo,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const SCENE = 50;
const ACCENT = "#38bdf8";
const INK = "#f8fafc";
const MUTED = "#94a3b8";
const PANEL = "#111c31";
const EDGE = "#1e2d47";
const FILL: ViewStyle = { position: "absolute", left: 0, top: 0, width: "100%", height: "100%" };

function Caption(props: { index: string; label: string; note: string }) {
  const frame = useCurrentFrame();
  return (
    <View
      style={{
        position: "absolute",
        left: 96,
        top: 72,
        gap: 12,
        padding: 24,
        borderRadius: 24,
        backgroundColor: "rgba(11, 18, 32, 0.86)",
        opacity: Math.min(1, frame() / 8),
      }}
    >
      <Text
        style={{ color: ACCENT, fontSize: 24, fontWeight: 700, letterSpacing: 3 }}
      >
        {props.index + "  " + props.label.toUpperCase()}</Text>
      <Text style={{ color: MUTED, fontSize: 28 }}>{props.note}</Text>
    </View>
  );
}

function Center(props: { children: JSX.Element }) {
  return <View style={{ ...FILL, alignItems: "center", justifyContent: "center" }}>{props.children}</View>;
}

function TitleScene() {
  return (
    <View style={FILL}>
      <Center>
        <TextMorph
          texts={["Native", "Motion", "Morph"]}
          at={[0, 16, 32]}
          durationInFrames={14}
          fontSize={210}
          fontWeight={800}
          color={INK}
        />
      </Center>
      <Caption
        index="01"
        label="TextMorph"
        note="Glyphs shared by two words glide to their new place; the rest blur in and out."
      />
    </View>
  );
}

const CARD_LABELS: Record<string, string> = { card: "Shared element", badge: "Live", dot: "New" };

function CardFace(props: { id: string }) {
  return (
    <View style={{ width: "100%", height: "100%", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: INK, fontSize: 40, fontWeight: 700 }}>{CARD_LABELS[props.id] ?? props.id}</Text>
    </View>
  );
}

function MorphScene() {
  return (
    <View style={FILL}>
      <MagicMove
        steps={[
          {
            at: 0,
            items: {
              card: { x: 660, y: 390, width: 600, height: 300, color: "#1e293b", radius: 24 },
              badge: { x: 700, y: 430, width: 180, height: 56, color: "#334155", radius: 28 },
            },
          },
          {
            at: 16,
            items: {
              card: { x: 520, y: 220, width: 880, height: 460, color: "#0369a1", radius: 56 },
              badge: { x: 560, y: 260, width: 240, height: 60, color: "#082f49", radius: 30 },
            },
          },
          {
            at: 38,
            items: {
              card: { x: 1180, y: 600, width: 520, height: 280, color: "#be185d", radius: 120, rotate: -6 },
              dot: { x: 1520, y: 250, width: 120, height: 120, color: "#7c3aed", radius: 60 },
            },
          },
        ]}
        render={(id) => <CardFace id={id} />}
      />
      <Caption
        index="02"
        label="MagicMove"
        note="Boxes move, resize, round, recolour and rotate between steps; new items fade in, removed ones fade out."
      />
    </View>
  );
}

function Slide(props: { color: string; title: string; text: string }) {
  return (
    <View style={{ ...FILL, backgroundColor: props.color, alignItems: "center", justifyContent: "center", gap: 24 }}>
      <Text style={{ color: INK, fontSize: 150, fontWeight: 800 }}>{props.title}</Text>
      <Text style={{ color: INK, fontSize: 36, opacity: 0.8 }}>{props.text}</Text>
    </View>
  );
}

function FlipFace(props: { color: string; label: string }) {
  return (
    <View
      style={{
        width: "100%",
        height: "100%",
        backgroundColor: props.color,
        borderRadius: 36,
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <Text style={{ color: INK, fontSize: 96, fontWeight: 800 }}>{props.label}</Text>
    </View>
  );
}

function TransitionScene() {
  return (
    <View style={FILL}>
      <CrossMorph
        style={{ left: 96, top: 300, width: 900, height: 480, borderRadius: 36 }}
        from={<Slide color="#1e293b" title="Draft" text="Still being written" />}
        to={<Slide color="#0c4a6e" title="Shipped" text="Out the door" />}
        at={2}
        durationInFrames={22}
      />
      <View style={{ position: "absolute", left: 1220, top: 300, width: 600, height: 480 }}>
        <Flip
          front={<FlipFace color="#0ea5e9" label="Front" />}
          back={<FlipFace color="#f472b6" label="Back" />}
          at={[20]}
          durationInFrames={22}
          radius={36}
        />
      </View>
      <Caption
        index="03"
        label="CrossMorph  ·  Flip"
        note="Two trees share one box, scaling and blurring through each other; a card turns over with perspective."
      />
    </View>
  );
}

function NumbersScene() {
  return (
    <View style={FILL}>
      <CountFlip from={0} to={12480} at={4} durationInFrames={36} fontSize={230} style={{ top: -120 }} />
      <View style={{ position: "absolute", left: 0, top: 760, width: "100%", alignItems: "center" }}>
        <Ticker words={["fast", "clear", "bold"]} fontSize={120} fontWeight={800} color={ACCENT} hold={22} slide={10} />
      </View>
      <Caption
        index="04"
        label="CountFlip  ·  Ticker"
        note="Split-flap digits roll through each change; a word swapper slides up one word at a time."
      />
    </View>
  );
}

function Panel(props: { x: number; y: number; width: number; height: number; children?: JSX.Element }) {
  return (
    <View
      style={{
        position: "absolute",
        left: props.x,
        top: props.y,
        width: props.width,
        height: props.height,
        backgroundColor: PANEL,
        borderRadius: 28,
        borderWidth: 2,
        borderColor: EDGE,
      }}
    >
      {props.children}
    </View>
  );
}

function Stat(props: { label: string; value: string }) {
  return (
    <View style={{ position: "absolute", left: 48, top: 40, gap: 14 }}>
      <Text style={{ color: MUTED, fontSize: 30 }}>{props.label}</Text>
      <Text style={{ color: INK, fontSize: 96, fontWeight: 800 }}>{props.value}</Text>
    </View>
  );
}

function MarkerScene() {
  return (
    <View style={FILL}>
      <Panel x={300} y={330} width={420} height={260}><Stat label="Revenue" value="$1.2M" /></Panel>
      <Panel x={760} y={330} width={420} height={260}><Stat label="Users" value="48k" /></Panel>
      <Panel x={1220} y={330} width={420} height={260}><Stat label="Churn" value="2.1%" /></Panel>
      <Text
        style={{
          position: "absolute",
          left: 300,
          top: 680,
          color: INK,
          fontSize: 56,
          fontWeight: 600,
        }}
      >
        Launch day</Text>
      <Text
        style={{
          position: "absolute",
          left: 300,
          top: 780,
          color: MUTED,
          fontSize: 56,
          fontWeight: 600,
        }}
      >
        Old price $99</Text>
      <Marker
        kind="circle"
        box={{ x: 808, y: 438, width: 191, height: 84 }}
        padding={12}
        at={2}
        durationInFrames={14}
      />
      <Marker kind="box" box={{ x: 1220, y: 330, width: 420, height: 260 }} at={10} durationInFrames={14} />
      <Marker kind="arrow" box={{ x: 340, y: 440, width: 300, height: 110 }} at={18} durationInFrames={14} />
      <Marker kind="strike" box={{ x: 300, y: 780, width: 420, height: 70 }} at={26} durationInFrames={14} />
      <Marker kind="highlight" box={{ x: 300, y: 680, width: 380, height: 66 }} at={34} durationInFrames={14} />
      <Caption
        index="05"
        label="Marker"
        note="Hand-drawn circles, boxes, arrows, strikes and highlights draw on over time around any box."
      />
    </View>
  );
}

function ChartBars() {
  const heights = [0.42, 0.66, 0.5, 0.82, 0.6, 0.94];
  return (
    <View
      style={{
        position: "absolute",
        left: 580,
        top: 580,
        width: 980,
        height: 220,
        flexDirection: "row",
        alignItems: "flex-end",
        gap: 40,
      }}
    >
      {heights.map((height) => (
        <View style={{ flexGrow: 1, height: height * 220, borderRadius: 14, backgroundColor: ACCENT, opacity: 0.85 }} />
      ))}
    </View>
  );
}

function DashboardPanel() {
  return (
    <View style={{ ...FILL, backgroundColor: "#0a1222" }}>
      <View
        style={{
          position: "absolute",
          left: 520,
          top: 260,
          width: 1100,
          height: 560,
          backgroundColor: PANEL,
          borderRadius: 28,
          borderWidth: 2,
          borderColor: EDGE,
        }}
      />
      <Text
        style={{
          position: "absolute",
          left: 580,
          top: 410,
          color: INK,
          fontSize: 44,
          fontWeight: 800,
        }}
      >
        Dashboard</Text>
      <Text style={{ position: "absolute", left: 580, top: 470, color: MUTED, fontSize: 30 }}>Weekly signups</Text>
      <ChartBars />
      <View
        style={{
          position: "absolute",
          left: 1240,
          top: 396,
          width: 320,
          height: 130,
          borderRadius: 22,
          backgroundColor: "#16233d",
          justifyContent: "center",
          paddingLeft: 36,
          gap: 8,
        }}
      >
        <Text style={{ color: MUTED, fontSize: 28 }}>Signups</Text>
        <Text style={{ color: INK, fontSize: 56, fontWeight: 800 }}>12,480</Text>
      </View>
    </View>
  );
}

function ZoomScene() {
  return (
    <View style={FILL}>
      <ZoomTo rect={{ x: 520, y: 260, width: 1100, height: 560 }} durationInFrames={50}>
        <View style={FILL}>
          <DashboardPanel />
          <FocusBox
            dim={0.6}
            ring={ACCENT}
            steps={[
              { at: 0, x: 1230, y: 386, width: 340, height: 150, radius: 22 },
              { at: 24, x: 570, y: 560, width: 1000, height: 250, radius: 28 },
            ]}
          />
        </View>
      </ZoomTo>
      <Caption
        index="06"
        label="ZoomTo  ·  FocusBox"
        note="The camera pushes into a panel and back out; a spotlight with a rounded hole moves between steps."
      />
    </View>
  );
}

const ROWS = [
  "Plan the cut",
  "Shoot the take",
  "Score the beat",
  "Grade the colour",
  "Mix the voice",
  "Export the cut",
  "Review with the team",
  "Ship it",
];

function ScrollScene() {
  return (
    <View style={FILL}>
      <Scrolly
        anchors={[{ at: 0, y: 0 }, { at: 24, y: 760 }, { at: 50, y: 1020 }]}
        height={780}
        style={{ left: 96, top: 230, width: 760 }}
      >
        <View style={{ width: "100%", gap: 18, padding: 24 }}>
          {ROWS.map((row, index) => (
            <View
              style={{
                height: 150,
                borderRadius: 24,
                backgroundColor: PANEL,
                borderWidth: 2,
                borderColor: EDGE,
                justifyContent: "center",
                paddingLeft: 40,
              }}
            >
              <Text style={{ color: MUTED, fontSize: 26 }}>{"0" + (index + 1)}</Text>
              <Text style={{ color: INK, fontSize: 42, fontWeight: 700 }}>{row}</Text>
            </View>
          ))}
        </View>
      </Scrolly>
      <View
        style={{
          position: "absolute",
          left: 960,
          top: 230,
          width: 864,
          height: 780,
          overflow: "hidden",
          borderRadius: 36,
        }}
      >
        <Parallax
          pan={{ x: -260, y: -40 }}
          durationInFrames={50}
          layers={[
            { depth: 0, children: <View style={{ ...FILL, backgroundColor: "#0c4a6e" }} /> },
            {
              depth: 0.35,
              children: (
                <View style={FILL}>
                  <View
                    style={{
                      position: "absolute",
                      left: 90,
                      top: 80,
                      width: 300,
                      height: 300,
                      borderRadius: 150,
                      backgroundColor: "#0ea5e9",
                      opacity: 0.5,
                    }}
                  />
                  <View
                    style={{
                      position: "absolute",
                      left: 420,
                      top: 420,
                      width: 380,
                      height: 380,
                      borderRadius: 190,
                      backgroundColor: "#f472b6",
                      opacity: 0.4,
                    }}
                  />
                </View>
              ),
            },
            {
              depth: 1,
              children: (
                <View
                  style={{
                    position: "absolute",
                    left: 170,
                    top: 300,
                    width: 520,
                    height: 260,
                    borderRadius: 32,
                    backgroundColor: "#f8fafc",
                    alignItems: "center",
                    justifyContent: "center",
                  }}
                >
                  <Text style={{ color: "#0f172a", fontSize: 64, fontWeight: 800 }}>Parallax</Text>
                </View>
              ),
            },
          ]}
        />
      </View>
      <Caption
        index="07"
        label="Scrolly  ·  Parallax"
        note="A tall list scrolls between anchors while layers at different depths drift past each other."
      />
    </View>
  );
}

const LOGOS = ["Acme", "Globex", "Initech", "Umbrella", "Hooli", "Vandelay"];

function DeviceScreen() {
  const heights = [0.42, 0.66, 0.5, 0.82, 0.6, 0.94];
  return (
    <View style={{ ...FILL, backgroundColor: "#0d1a30", padding: 36, gap: 28 }}>
      <Text style={{ color: INK, fontSize: 34, fontWeight: 800 }}>Weekly signups</Text>
      <View style={{ flexDirection: "row", alignItems: "flex-end", gap: 22, height: 230 }}>
        {heights.map((height) => (
          <View
            style={{
              flexGrow: 1,
              height: height * 230,
              borderRadius: 10,
              backgroundColor: ACCENT,
              opacity: 0.85,
            }}
          />
        ))}
      </View>
    </View>
  );
}

function ShowcaseScene() {
  return (
    <View style={FILL}>
      <View style={{ position: "absolute", left: 96, top: 250, width: 900, height: 640 }}>
        <LogoGrid
          columns={3}
          cellWidth={260}
          cellHeight={150}
          gap={28}
          items={LOGOS.map((name, index) => (
            <Text
              style={{
                color: INK,
                fontSize: 44,
                fontWeight: index % 2 === 0 ? 800 : 500,
                letterSpacing: 1,
              }}
            >
              {name}</Text>
          ))}
        />
      </View>
      <View style={{ position: "absolute", left: 1080, top: 240, width: 760, height: 660 }}>
        <DeviceShowcase width={640} height={400} tilt={{ x: 14, y: -22 }}>
          <DeviceScreen />
        </DeviceShowcase>
      </View>
      <Caption
        index="08"
        label="LogoGrid  ·  DeviceShowcase"
        note="Cells reveal in sequence; a card tilts into perspective with a glint across its face."
      />
    </View>
  );
}

function Morph() {
  return (
    <View style={{ ...FILL, backgroundColor: "#0b1220" }}>
      <Sequence from={0} durationInFrames={SCENE}><TitleScene /></Sequence>
      <Sequence from={SCENE} durationInFrames={SCENE}><MorphScene /></Sequence>
      <Sequence from={SCENE * 2} durationInFrames={SCENE}><TransitionScene /></Sequence>
      <Sequence from={SCENE * 3} durationInFrames={SCENE}><NumbersScene /></Sequence>
      <Sequence from={SCENE * 4} durationInFrames={SCENE}><MarkerScene /></Sequence>
      <Sequence from={SCENE * 5} durationInFrames={SCENE}><ZoomScene /></Sequence>
      <Sequence from={SCENE * 6} durationInFrames={SCENE}><ScrollScene /></Sequence>
      <Sequence from={SCENE * 7} durationInFrames={SCENE}><ShowcaseScene /></Sequence>
    </View>
  );
}

mount(() => (
  <Composition id="morph" width={WIDTH} height={HEIGHT} fps={30} durationInFrames={SCENE * 8} component={Morph} />
));
