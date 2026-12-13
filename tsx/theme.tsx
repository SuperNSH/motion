import type { JSX } from "nsh";

import { resolveStyle, ThemeContext, type StyleId, type StylePreset } from "./styles";

export type ThemeProviderProps = { theme: StyleId | StylePreset; children?: unknown };

export function ThemeProvider(props: ThemeProviderProps): JSX.Element {
  return <ThemeContext.Provider value={resolveStyle(props.theme)}>{props.children as JSX.Element}</ThemeContext.Provider>;
}
