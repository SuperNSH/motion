import { mount } from "nsh";
import { Composition, seconds } from "supermotion";

mount(() => <Composition id="bare" width={320} height={180} fps={30} durationInFrames={seconds(2)} component={() => null} />);
