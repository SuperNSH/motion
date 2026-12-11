import { mount } from "nsh";
import { Composition, seconds } from "nsh-motion";

mount(() => <Composition id="bare" width={320} height={180} fps={30} durationInFrames={seconds(2)} component={() => null} />);
