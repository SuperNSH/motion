import { mount } from "nsh";
import {
  cancelRender,
  catmullRom,
  Composition,
  makeCallout,
  makeCircle,
  makeRect,
  morphPath,
  parsePath,
  pathBounds,
  pathLength,
  pointAtLength,
  reversePath,
  scanSvg,
  subpath,
  svgPaths,
  tangentAtLength,
  transformPath,
} from "supermotion";

function near(actual: number, expected: number, tolerance: number, label: string): void {
  if (!(Math.abs(actual - expected) <= tolerance)) cancelRender(`${label}: expected ${expected}, got ${actual}`);
}

function same(actual: unknown, expected: unknown, label: string): void {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    cancelRender(`${label}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
  }
}

function throws(action: () => unknown, fragment: string, label: string): void {
  try {
    action();
  } catch (error) {
    if (String(error).includes(fragment)) return;
    cancelRender(`${label}: the error ${String(error)} does not mention ${fragment}`);
    return;
  }
  cancelRender(`${label}: no error was thrown`);
}

function Scene() {
  near(pathLength("M0 0 L100 0"), 100, 1e-9, "line length");
  near(pathLength("M 0 0 A 50 50 0 0 1 100 0"), Math.PI * 50, 0.05, "half circle length");
  near(pathLength(makeCircle({ cx: 0, cy: 0, radius: 100 })), 2 * Math.PI * 100, 0.1, "circle length");
  near(pathLength(makeRect({ x: 0, y: 0, width: 100, height: 50 })), 300, 1e-9, "rect length");
  near(pathLength("M0 0 L100 0 L100 100 Z"), 200 + Math.hypot(100, 100), 1e-9, "closed triangle length counts the closing line");
  near(pathLength("m10 10 l5 0 h5 v5 z"), 5 + 5 + 5 + Math.hypot(10, 5), 1e-9, "relative commands");
  const bounds = pathBounds("M0 0 C 0 100 100 100 100 0");
  near(bounds.x, 0, 1e-9, "bounds x");
  near(bounds.width, 100, 1e-9, "bounds width");
  near(bounds.height, 75, 1e-9, "bounds height from the curve's extreme");
  const point = pointAtLength("M0 0 L100 0", 25);
  near(point.x, 25, 1e-9, "pointAtLength x");
  near(point.y, 0, 1e-9, "pointAtLength y");
  near(pointAtLength("M0 0 L100 0", 500).x, 100, 1e-9, "pointAtLength clamps past the end");
  const tangent = tangentAtLength("M0 0 L0 100", 50);
  near(tangent.dy, 1, 1e-9, "tangent dy");
  near(tangent.angle, 90, 1e-9, "tangent angle");
  near(pathLength(subpath("M0 0 L100 0 L100 100", 50, 150)), 100, 1e-6, "subpath length");
  same(subpath("M0 0 L100 0 L100 100", 50, 150)[0].x, 50, "subpath starts at 50");
  near(pathLength(reversePath("M0 0 L100 0 L100 100")), 200, 1e-9, "reversed length");
  same(reversePath("M0 0 L10 0 L10 10")[0].x, 10, "reversed starts at the last point");
  same(transformPath("M1 2 L3 4", [2, 0, 0, 2, 10, 10])[0].x, 12, "transform scales and moves");
  const morph = morphPath("M0 0 L10 0 L10 10 Z", "M0 0 L0 10 L10 10 Z");
  same(morph(0), parsePath("M0 0 L10 0 L10 10 Z"), "morph at 0 is the source");
  same(morph(1), parsePath("M0 0 L0 10 L10 10 Z"), "morph at 1 is the target");
  same(morph(0.5).length, 1, "morph keeps one contour in the middle");
  same(morph(0.5)[0].closed, true, "morph of closed contours stays closed");
  throws(() => parsePath("M0 0 X 1 2"), 'unknown command "X"', "unknown command");
  throws(() => parsePath("L0 0"), "must start with M", "missing moveto");
  throws(() => pointAtLength("", 1), "no segments", "empty path");
  near(pointAtLength("M0 0 L10 0 M20 20 L30 20", 10).x, 10, 1e-9, "the end of a subpath stays on that subpath");
  same(tangentAtLength("M5 5 L5 5", 0), { dx: 1, dy: 0, angle: 0 }, "a degenerate tangent points along x");
  const repeated = catmullRom([{ x: 0, y: 0 }, { x: 0, y: 0 }, { x: 10, y: 0 }]);
  same(repeated[0].curves.length, 1, "repeated points collapse into one curve");
  near(repeated[0].curves[0][0], 10 / 6, 1e-9, "a repeated point does not overshoot");
  same(morphPath("M 0 0 C 0 100 100 100 100 0 Z", "M 0 0 C 0 100 100 100 100 0 Z")(0.5), parsePath("M 0 0 C 0 100 100 100 100 0 Z"), "identical contours morph to themselves");
  const halfway = pathBounds(morphPath("M0 0 L10 0 L10 10 L0 10 Z", "M10 0 L20 0 L20 10 L10 10 Z")(0.5));
  near(halfway.x, 5, 1e-9, "matching corners blend linearly");
  near(halfway.width, 10, 1e-9, "matching corners keep the width");
  const joined = svgPaths('<svg viewBox="0 0 10 10"><path d="M0 0 L9 9" stroke="red" stroke-linecap="round" stroke-linejoin="bevel"/></svg>').shapes[0];
  same([joined.cap, joined.join], ["round", "bevel"], "stroke-linecap and stroke-linejoin are read");
  same(svgPaths('<svg viewBox="0 0 10 10"><rect width="10" height="10" fill="&#35;f00"/></svg>').shapes[0].fill, "#f00", "a decimal character reference decodes");
  same(svgPaths('<svg viewBox="0 0 10 10"><rect width="10" height="10" fill="&#x23;0f0"/></svg>').shapes[0].fill, "#0f0", "a hex character reference decodes");
  throws(() => svgPaths('<svg viewBox="0 0 10 10"><path d="M0 0 L9 9" stroke="red" stroke-linecap="square2"/></svg>'), "must be one of butt, round, square", "an unknown line cap");
  throws(() => makeCallout({ x: 0, y: 0, width: 60, height: 40, tail: [30, 60] }), "must be at least 40", "a callout base needs 40 units");
  const svg = svgPaths('<svg viewBox="0 0 24 24"><g fill="red" transform="translate(2 3)"><rect x="1" y="1" width="4" height="4"/></g></svg>');
  same(svg.viewBox, { x: 0, y: 0, width: 24, height: 24 }, "svg viewBox");
  same(svg.shapes[0].fill, "red", "svg fill is inherited from the group");
  near(svg.shapes[0].data[0].x, 3, 1e-9, "svg group transform moves the rect");
  const unsupported = scanSvg('<svg viewBox="0 0 10 10"><text>hi</text></svg>');
  if (!("unsupported" in unsupported)) cancelRender("a text element must be reported as unsupported");
  throws(() => svgPaths('<svg viewBox="0 0 10 10"><rect width="10" height="10" x="5%"/></svg>'), "not a plain number", "percent lengths");
  throws(() => svgPaths("<svg>"), "malformed SVG", "truncated svg");
  return <Composition id="geometry" width={320} height={200} fps={30} durationInFrames={1} component={() => null} />;
}

mount(() => <Scene />);
