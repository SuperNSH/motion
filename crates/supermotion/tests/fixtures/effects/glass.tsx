import { mount } from "nsh";
import { AbsoluteFill, Composition, Glass, ThemeProvider } from "supermotion";

const SIZE = { width: 400, height: 300, fps: 30, durationInFrames: 10 };

mount(() => [
  <Composition
    id="dark"
    {...SIZE}
    component={() => (
      <AbsoluteFill style={{ backgroundColor: "#0b1120", alignItems: "center", justifyContent: "center" }}>
        <Glass style={{ width: 200, height: 120 }} />
      </AbsoluteFill>
    )}
  />,
  <Composition
    id="light"
    {...SIZE}
    component={() => (
      <ThemeProvider theme="editorial-folio">
        <AbsoluteFill style={{ backgroundColor: "#f3ede2", alignItems: "center", justifyContent: "center" }}>
          <Glass style={{ width: 200, height: 120 }} />
        </AbsoluteFill>
      </ThemeProvider>
    )}
  />,
]);
