import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";
import { type CompositionEntry, previewCompositions, previewOwner, registerComposition, unregisterComposition } from "../../../../tsx/host.ts";

// The preview's registry: the owner is the first registered composition, and an unregistered object removes only itself.
const failures: string[] = [];
const equal = (name: string, actual: unknown, expected: unknown) => {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    failures.push(`${name}: ${JSON.stringify(actual)} != ${JSON.stringify(expected)}`);
  }
};
const entry = (id: string): CompositionEntry => ({
  id,
  width: 1,
  height: 1,
  fps: 30,
  durationInFrames: 1,
  component: () => null,
  defaultProps: {},
});
const ids = () => previewCompositions().map((item) => item.id);

const a = entry("a");
const b = entry("b");
registerComposition(a);
registerComposition(b);
equal("the first registered owns the window", previewOwner(), "a");
equal("both are listed", ids(), ["a", "b"]);
unregisterComposition(a);
equal("the owner moves to the next one", previewOwner(), "b");
unregisterComposition(b);
registerComposition(entry("c"));
equal("a renamed composition leaves its new id", ids(), ["c"]);
equal("and owns the window", previewOwner(), "c");
const c2 = entry("c");
registerComposition(c2);
equal("a duplicate id replaces, it does not append", ids(), ["c"]);
unregisterComposition(entry("c"));
equal("an object that is not registered removes nothing", ids(), ["c"]);
unregisterComposition(c2);
equal("nothing is left", ids(), []);
equal("no owner when nothing is registered", previewOwner(), null);

// A composition that re-renders (its entry removed, then added again) keeps its place as the owner.
const x = entry("x");
const y = entry("y");
registerComposition(x);
registerComposition(y);
unregisterComposition(x);
const x2 = entry("x");
registerComposition(x2);
equal("a re-rendered owner keeps its place", previewOwner(), "x");
equal("and the order holds", ids(), ["x", "y"]);
unregisterComposition(x2);
unregisterComposition(y);
equal("the re-rendered ids leave nothing behind", ids(), []);

function Scene() {
  return (
    <AbsoluteFill>
      <Text>{failures.length === 0 ? "ok" : failures.join("\n")}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="registry-check" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
