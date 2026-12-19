import { Canvas, mount } from "nsh";
import { AbsoluteFill, Composition, getWaveformPortion, smoothedBands, useAudioData, useCurrentFrame, useWaveform } from "supermotion";

type Props = { src: string };

function Scene(props: Props) {
  const waveform = useWaveform(props.src, { points: 400 });
  const data = useAudioData(props.src, { bands: 8 });
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Canvas
        style={{ width: 320, height: 60 }}
        draw={(cx) => {
          cx.fillStyle = "#ffffff";
          const bars = getWaveformPortion(waveform(), { startTimeInSeconds: 0.5, durationInSeconds: 2, numberOfSamples: 4 });
          for (const bar of bars) cx.fillRect(bar.index * 80, 0, 80, bar.amplitude * 40);
          const loudest = Math.max(...smoothedBands(data(), frame(), { fps: 30, release: 0.1 }));
          cx.fillRect(0, 40, loudest * 320, 10);
        }}
      />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="portion" width={320} height={60} fps={30} durationInFrames={120} component={Scene} defaultProps={{ src: "" }} />
));
