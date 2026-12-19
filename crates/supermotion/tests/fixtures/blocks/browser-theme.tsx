import { mount, View } from "nsh";
import { AbsoluteFill, BrowserFrame, Composition, PhoneFrame, ThemeProvider } from "supermotion";

const SIZE = { width: 1080, height: 720, fps: 30, durationInFrames: 60 };

function Stage(props: { bg?: string; children?: unknown }) {
  return (
    <AbsoluteFill style={{ backgroundColor: props.bg ?? "#000000", justifyContent: "center", alignItems: "center" }}>
      {props.children}
    </AbsoluteFill>
  );
}

const Body = () => <View style={{ width: "100%", height: "100%", backgroundColor: "#10b981" }} />;

mount(() => [
  <Composition
    id="browser-dark"
    {...SIZE}
    component={() => (
      <Stage>
        <BrowserFrame theme="dark" url="app.nsh.dev" style={{ width: 900, height: 540 }}>
          <Body />
        </BrowserFrame>
      </Stage>
    )}
  />,
  <Composition
    id="browser-auto-dark"
    {...SIZE}
    component={() => (
      <ThemeProvider theme="kinetic-broadcast">
        <Stage>
          <BrowserFrame url="app.nsh.dev" style={{ width: 900, height: 540 }}>
            <Body />
          </BrowserFrame>
        </Stage>
      </ThemeProvider>
    )}
  />,
  <Composition
    id="browser-auto-light"
    {...SIZE}
    component={() => (
      <ThemeProvider theme="editorial-folio">
        <Stage>
          <BrowserFrame url="app.nsh.dev" style={{ width: 900, height: 540 }}>
            <Body />
          </BrowserFrame>
        </Stage>
      </ThemeProvider>
    )}
  />,
  <Composition
    id="browser-explicit-light"
    {...SIZE}
    component={() => (
      <ThemeProvider theme="kinetic-broadcast">
        <Stage>
          <BrowserFrame theme="light" url="app.nsh.dev" style={{ width: 900, height: 540 }}>
            <Body />
          </BrowserFrame>
        </Stage>
      </ThemeProvider>
    )}
  />,
  <Composition
    id="phone-dark"
    {...SIZE}
    component={() => (
      <Stage bg="#808080">
        <PhoneFrame theme="dark">
          <Body />
        </PhoneFrame>
      </Stage>
    )}
  />,
  <Composition
    id="phone-light"
    {...SIZE}
    component={() => (
      <Stage bg="#808080">
        <PhoneFrame theme="light">
          <Body />
        </PhoneFrame>
      </Stage>
    )}
  />,
  <Composition
    id="browser-bad-theme"
    {...SIZE}
    component={() => (
      <Stage>
        <BrowserFrame theme={"neon" as never} url="app.nsh.dev" />
      </Stage>
    )}
  />,
]);
