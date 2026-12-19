import { mount } from "nsh";
import { AbsoluteFill, Composition, QrCode } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#ffffff", alignItems: "center", justifyContent: "center" }}>
      <QrCode value="https://supermotion.fyi/" ecc="M" size={1000} quietZone={4} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="qr" width={1000} height={1000} fps={30} durationInFrames={30} component={Scene} />);
