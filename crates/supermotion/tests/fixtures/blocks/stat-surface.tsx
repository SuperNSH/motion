import { mount } from "nsh";
import { AbsoluteFill, Composition, StatCard, ThemeProvider } from "supermotion";

const SIZE = { width: 1000, height: 600, fps: 30, durationInFrames: 60 };

mount(() => [
  <Composition
    id="editorial"
    {...SIZE}
    component={() => (
      <ThemeProvider theme="editorial-folio">
        <AbsoluteFill style={{ backgroundColor: "#f3ede2", alignItems: "center", justifyContent: "center" }}>
          <StatCard value={420} label="RELEASES" countFrames={1} style={{ width: 400, height: 220 }} />
        </AbsoluteFill>
      </ThemeProvider>
    )}
  />,
  <Composition
    id="neobrutal"
    {...SIZE}
    component={() => (
      <ThemeProvider theme="neobrutal-zine">
        <AbsoluteFill style={{ backgroundColor: "#ffe14a", alignItems: "center", justifyContent: "center" }}>
          <StatCard value={420} label="RELEASES" countFrames={1} style={{ width: 400, height: 220 }} />
        </AbsoluteFill>
      </ThemeProvider>
    )}
  />,
]);
