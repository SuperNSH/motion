import type { ViewStyle } from "nsh";

export type StyleProp = ViewStyle | (() => ViewStyle);

export function styleOf(style: StyleProp | undefined): ViewStyle {
  if (style === undefined) return {};
  return typeof style === "function" ? style() : style;
}
