import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame, useVideoConfig } from "supermotion";
import studioHdr from "./studio.hdr?url";

type Props = { mode?: string };

function BlurScene(props: Props) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const mode = props.mode ?? "anim";
  const motionBlur =
    mode === "none" || mode === "hdr_none"
      ? undefined
      : mode === "samples1"
        ? { samples: 1, shutterAngle: 180 }
        : mode === "shutter0"
          ? { samples: 4, shutterAngle: 0 }
          : mode === "narrow"
            ? { samples: 8, shutterAngle: 90 }
            : mode === "wide"
              ? { samples: 8, shutterAngle: 360 }
              : mode === "hdr"
                ? { samples: 4, shutterAngle: 360 }
                : mode === "sky"
                  ? { samples: 4, shutterAngle: 270 }
                  : mode === "bad-samples"
                    ? { samples: 0 }
                    : mode === "bad-samples-high"
                      ? { samples: 17 }
                      : mode === "bad-samples-float"
                        ? { samples: 2.5 }
                        : mode === "bad-shutter"
                          ? { samples: 4, shutterAngle: 400 }
                          : mode === "bad-shutter-neg"
                            ? { samples: 4, shutterAngle: -10 }
                            : { samples: 4, shutterAngle: 180 };

  if (mode === "hdr" || mode === "hdr_none") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D
          width={160}
          height={120}
          camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }}
          environment="none"
          toneMapping="aces"
          antialias={1}
          motionBlur={motionBlur}
        >
          <Mesh geometry="plane" args={[20, 20]} position={[0, 0, -0.5]} material={{ color: "#000000", unlit: true }} />
          <Mesh
            geometry="box"
            args={[0.25, 0.25, 0.25]}
            position={() => [(frame() - 1) * 1.4, 0, 0]}
            material={{ color: "#000000", emissive: "#ffffff", emissiveIntensity: 20 }}
          />
        </Scene3D>
      </View>
    );
  }

  if (mode === "sky") {
    return (
      <View style={{ width: 160, height: 120 }}>
        <Scene3D
          width={160}
          height={120}
          camera={() => {
            const angle = (frame() - 1) * 0.65;
            return {
              position: [Math.sin(angle) * 4, 0.4, Math.cos(angle) * 4],
              target: [0, 0, 0],
              fov: 45,
            };
          }}
          environment={{ src: studioHdr }}
          background="environment"
          antialias={1}
          motionBlur={motionBlur}
        >
          <Mesh geometry="sphere" args={[0.45]} material={{ color: "#e5e7eb", metalness: 0.9, roughness: 0.15 }} />
        </Scene3D>
      </View>
    );
  }

  if (mode === "bloom") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#05070c" }}>
        <Scene3D
          width={160}
          height={120}
          camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }}
          environment="none"
          background="#05070c"
          toneMapping="aces"
          antialias={4}
          bloom={{ threshold: 1.0, intensity: 0.6, radius: 0.03 }}
          motionBlur={motionBlur}
        >
          <Mesh
            geometry="sphere"
            args={[0.3]}
            position={() => [(frame() - 1) * 1.1, 0, 0]}
            material={{ color: "#111111", emissive: "#38bdf8", emissiveIntensity: 6 }}
          />
        </Scene3D>
      </View>
    );
  }

  if (mode === "gltf") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D
          width={160}
          height={120}
          camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 45 }}
          environment="none"
          background="#000000"
          antialias={1}
          motionBlur={{ samples: 4, shutterAngle: 360 }}
        >
          <Light type="ambient" intensity={1} color="#ffffff" />
          <Mesh src="slider.gltf" animation="Slide" animationTime={() => frame() / fps} />
        </Scene3D>
      </View>
    );
  }

  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }}
        environment="none"
        background="#000000"
        toneMapping="linear"
        antialias={1}
        motionBlur={motionBlur}
      >
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Mesh
          geometry="box"
          args={[0.5, 0.5, 0.5]}
          position={() => [(frame() - 1) * 1.5, 0, 0]}
          material={{ color: "#ff2222", unlit: true }}
        />
      </Scene3D>
    </View>
  );
}

mount(() => (
  <Composition id="blur" width={160} height={120} fps={4} durationInFrames={4} component={BlurScene} />
));
