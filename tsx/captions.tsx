import { computed, Text, View, type JSX, type ViewStyle } from "nsh";

import type { CaptionMetadata, CaptionWord } from "./caption-io";
import { ConfigContext, FrameContext, isAudioPass } from "./host";
import { ambientStyle, toCaptionTheme, type CaptionTheme, type StyleId, type StylePreset } from "./styles";

export type CaptionPage = { startMs: number; endMs: number; words: CaptionWord[] };

type CaptionPageOptions = { maxWords?: number; maxGapMs?: number; maxEm?: number };

export type CaptionMode = "page" | "word" | "highlight" | "karaoke" | "reveal" | "pop" | "pill";

export type CaptionPreset = "bold" | "clean" | "news" | "neon" | "tiktok" | "glass";

export type CaptionPlacement = "top" | "center" | "bottom";

export type CaptionWordState = {
  index: number;
  active: () => boolean;
  spoken: () => boolean;
  upcoming: () => boolean;
  progress: () => number;
  elapsedMs: () => number;
  speaker?: string;
  metadata?: CaptionMetadata;
};

export type CaptionsProps = {
  words: CaptionWord[];
  mode?: CaptionMode;
  preset?: CaptionPreset;
  placement?: CaptionPlacement;
  safeArea?: boolean;
  maxLines?: number;
  maxWords?: number;
  maxGapMs?: number;
  offsetMs?: number;
  style?: ViewStyle;
  wordStyle?: ViewStyle;
  activeStyle?: ViewStyle;
  spokenStyle?: ViewStyle;
  upcomingStyle?: ViewStyle;
  renderWord?: (word: CaptionWord, state: CaptionWordState) => JSX.Element;
  stylePreset?: StyleId | StylePreset;
};

type Preset = {
  fontSize: number;
  fontWeight: "bold" | number;
  color: string;
  shadow: string;
  activeColor: string;
  upcomingColor: string;
  accent: string;
  accentText: string;
  chip: string;
  uppercase: boolean;
  letterSpacing: number;
  defaultMode?: CaptionMode;
  cardBg?: string;
  cardBorder?: string;
  cardShadow?: string;
  cardRadius?: number;
  tintUpcoming?: boolean;
};

type WordSlot = { page: CaptionPage; index: number; word: CaptionWord };

type WordFrame = { active: boolean; spoken: boolean; upcoming: boolean; progress: number; elapsedMs: number; accent: number };

const PRESETS: Record<CaptionPreset, Preset> = {
  bold: {
    fontSize: 64,
    fontWeight: "bold",
    color: "#ffffff",
    shadow: "0 4px 12px rgba(0, 0, 0, 0.85)",
    activeColor: "#facc15",
    upcomingColor: "#9ca3af",
    accent: "#facc15",
    accentText: "#111827",
    chip: "rgba(0, 0, 0, 0.55)",
    uppercase: false,
    letterSpacing: 0,
  },
  clean: {
    fontSize: 60,
    fontWeight: 600,
    color: "#f8fafc",
    shadow: "0 2px 10px rgba(0, 0, 0, 0.6)",
    activeColor: "#7dd3fc",
    upcomingColor: "#64748b",
    accent: "#0369a1",
    accentText: "#f0f9ff",
    chip: "rgba(15, 23, 42, 0.6)",
    uppercase: false,
    letterSpacing: 0,
  },
  news: {
    fontSize: 56,
    fontWeight: 800,
    color: "#ffffff",
    shadow: "none",
    activeColor: "#ffffff",
    upcomingColor: "#d1d5db",
    accent: "#dc2626",
    accentText: "#ffffff",
    chip: "#111827",
    uppercase: true,
    letterSpacing: 1,
  },
  neon: {
    fontSize: 62,
    fontWeight: 700,
    color: "#fdf4ff",
    shadow: "0 0 16px #c026d3",
    activeColor: "#67e8f9",
    upcomingColor: "#a855f7",
    accent: "#0e7490",
    accentText: "#ecfeff",
    chip: "rgba(24, 6, 36, 0.6)",
    uppercase: false,
    letterSpacing: 0,
  },
  tiktok: {
    fontSize: 70,
    fontWeight: 900,
    color: "#ffffff",
    shadow: "0 2px 10px rgba(0, 0, 0, 0.9)",
    activeColor: "#fde047",
    upcomingColor: "#e4e4e7",
    accent: "#fe2c55",
    accentText: "#ffffff",
    chip: "rgba(0, 0, 0, 0)",
    uppercase: false,
    letterSpacing: 0,
  },
  glass: {
    fontSize: 52,
    fontWeight: 600,
    color: "#f8fafc",
    shadow: "none",
    activeColor: "#7dd3fc",
    upcomingColor: "#cbd5e1",
    accent: "rgba(56, 189, 248, 0.24)",
    accentText: "#ffffff",
    chip: "rgba(10, 15, 28, 0.84)",
    uppercase: false,
    letterSpacing: 0,
    defaultMode: "highlight",
    cardBg: "rgba(10, 15, 28, 0.84)",
    cardBorder: "rgba(255, 255, 255, 0.14)",
    cardShadow: "0 12px 32px rgba(0, 0, 0, 0.32)",
    cardRadius: 18,
    tintUpcoming: true,
  },
};

const MODES: readonly CaptionMode[] = ["page", "word", "highlight", "karaoke", "reveal", "pop", "pill"];
const PRESET_NAMES: readonly CaptionPreset[] = ["bold", "clean", "news", "neon", "tiktok", "glass"];
const PLACEMENTS: readonly CaptionPlacement[] = ["top", "center", "bottom"];
const JUSTIFY: Record<CaptionPlacement, ViewStyle["justifyContent"]> = {
  top: "flex-start",
  center: "center",
  bottom: "flex-end",
};

const SENTENCE_END = /[.!?…。！？]["'”’)\]]*$/;
const WIDE = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}　-〿＀-￯]/u;
const UPPERCASE = /\p{Lu}/u;
const JOINED_BEFORE = /(?:[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}々ー][)\]}”’」』）】》〉!?,.;:。、，．！？；：…‥]*|[)\]}”’」』）】》〉!?,.;:。、，．！？；：…‥]+|[(\[{“‘「『（【《〈¿¡])$/u;
const JOINED_AFTER = /^(?:[)\]}”’」』）】》〉!?,.;:。、，．！？；：…‥]|[(\[{“‘「『（【《〈¿¡]*[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}々ー])/u;
const RIGHT_TO_LEFT = /[֐-ࣿיִ-﷿ﹰ-ﻼ]/;
const DIGIT = /[0-9٠-٩۰-۹]/;
const LETTER = /\p{L}/u;

const BOX_PADDING = 14;
const GAP_EM = 0.3;
const LINE_FILL = 0.9;
const MASK_EDGE_PERCENT = 1.2;
const ACCENT_FADE_MS = 120;
const REVEAL_MS = 200;
const REVEAL_RISE_EM = 0.3;
const WORD_POP_MS = 150;
const WORD_SCALE = 1.2;
const POP_MS = 300;
const POP_PEAK = 1.15;

const ROW: ViewStyle = {
  width: "100%",
  flexDirection: "row",
  flexWrap: "wrap",
  justifyContent: "center",
  alignItems: "center",
};

const CLUSTER: ViewStyle = {
  flexDirection: "row",
  flexWrap: "wrap",
  justifyContent: "center",
  alignItems: "center",
  maxWidth: "100%",
  direction: "ltr",
};

export function captionPages(words: CaptionWord[], options: CaptionPageOptions = {}): CaptionPage[] {
  const maxWords = options.maxWords ?? 4;
  const maxGapMs = options.maxGapMs ?? 600;
  const maxEm = options.maxEm ?? Infinity;
  if (!Number.isInteger(maxWords) || maxWords < 1) {
    throw new Error(`captionPages: maxWords must be a whole number of at least 1; got ${maxWords}`);
  }
  if (!(maxGapMs >= 0)) throw new Error(`captionPages: maxGapMs must be 0 or more; got ${maxGapMs}`);
  if (!(maxEm > 0)) throw new Error(`captionPages: maxEm must be above 0; got ${maxEm}`);
  const groups: CaptionWord[][] = [];
  let current: CaptionWord[] = [];
  let end = -Infinity;
  let em = 0;
  let units = 0;
  for (const word of words) {
    const last = current[current.length - 1];
    let joined = last !== undefined && joins(last, word);
    if (
      last !== undefined &&
      ((!joined && units >= maxWords) ||
        word.startMs < last.startMs ||
        word.startMs - end > maxGapMs ||
        em + (joined ? 0 : GAP_EM) + emOf(word.text) > maxEm)
    ) {
      groups.push(current);
      current = [];
      end = -Infinity;
      em = 0;
      units = 0;
      joined = false;
    }
    em += current.length === 0 ? emOf(word.text) : (joined ? 0 : GAP_EM) + emOf(word.text);
    if (!joined) units += 1;
    current.push(word);
    end = Math.max(end, word.endMs);
    if (SENTENCE_END.test(word.text)) {
      groups.push(current);
      current = [];
      end = -Infinity;
      em = 0;
      units = 0;
    }
  }
  if (current.length > 0) groups.push(current);
  const pages = groups.map((group) => ({
    startMs: group[0].startMs,
    endMs: group.reduce((latest, word) => Math.max(latest, word.endMs), -Infinity),
    words: group,
  }));
  for (let index = 1; index < pages.length; index++) {
    const previous = pages[index - 1];
    const page = pages[index];
    if (page.startMs < previous.endMs) {
      const delay = previous.endMs - page.startMs;
      page.words = page.words.map((word) => ({ ...word, startMs: word.startMs + delay, endMs: word.endMs + delay }));
      page.startMs += delay;
      page.endMs += delay;
    }
  }
  for (let index = 0; index + 1 < pages.length; index++) {
    if (pages[index + 1].startMs - pages[index].endMs <= maxGapMs) pages[index].endMs = pages[index + 1].startMs;
  }
  return pages;
}

export function captionPageAt(pages: CaptionPage[], ms: number): number {
  const index = lastStartedAt(pages, ms);
  return index >= 0 && ms < pages[index].endMs ? index : -1;
}

export function captionWordAt(words: CaptionWord[], ms: number): number {
  return lastStartedAt(words, ms);
}

export function startsRightToLeft(words: CaptionWord[]): boolean {
  for (const word of words) {
    for (const character of word.text) {
      if (DIGIT.test(character)) continue;
      if (RIGHT_TO_LEFT.test(character)) return true;
      if (LETTER.test(character)) return false;
    }
  }
  return false;
}

export function Captions(props: CaptionsProps) {
  if (isAudioPass()) return null;
  const config = ConfigContext();
  const placement = choose(props.placement, PLACEMENTS, "bottom", "placement");
  const safeArea = props.safeArea ?? true;
  if (typeof safeArea !== "boolean") throw new Error(`Captions: safeArea must be true or false; got ${String(safeArea)}`);
  const points = pointsOf(config);
  const sideMargin = points(safeArea ? 60 : 24);
  const verticalMargin = points(safeArea ? 90 : 24);
  const pageStyle: ViewStyle = {
    position: "absolute",
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
    justifyContent: JUSTIFY[placement],
    alignItems: "center",
    paddingLeft: sideMargin,
    paddingRight: sideMargin,
    paddingTop: placement === "top" ? verticalMargin : 0,
    paddingBottom: placement === "bottom" ? verticalMargin : 0,
    ...props.style,
  };
  const shape = computed(
    () => [props.mode, props.preset, props.stylePreset, props.words, props.maxLines, props.maxWords, props.maxGapMs],
    { equals: sameItems },
  );
  const page = (): JSX.Element => {
    shape();
    return <CaptionsPage captions={props} sideMargin={sideMargin} />;
  };
  return <View style={pageStyle}>{page()}</View>;
}

function CaptionsPage(page: { captions: CaptionsProps; sideMargin: number }) {
  const props = page.captions;
  const sideMargin = page.sideMargin;
  const parent = FrameContext();
  const config = ConfigContext();
  const style = props.preset === undefined ? captionThemeOf(props.stylePreset) : null;
  const chosenPreset = style === null ? choose(props.preset, PRESET_NAMES, "bold", "preset") : null;
  const preset =
    style === null ? (chosenPreset === "glass" ? glassPresetFor(ambientStyle()) : PRESETS[chosenPreset!]) : presetOfStyle(style);
  const mode = choose(props.mode ?? style?.mode ?? preset.defaultMode, MODES, "page", "mode");
  const maxLines = props.maxLines ?? 2;
  if (!Number.isInteger(maxLines) || maxLines < 1) {
    throw new Error(`Captions: maxLines must be a whole number of at least 1; got ${maxLines}`);
  }
  const points = pointsOf(config);
  const fontSize = points(preset.fontSize * (mode === "word" ? WORD_SCALE : 1));
  const boxed = mode === "highlight" || mode === "pill";
  const boxPadding = boxed ? 2 * points(BOX_PADDING) : 0;
  const pages = captionPages(props.words, {
    maxWords: props.maxWords,
    maxGapMs: props.maxGapMs,
    maxEm: (maxLines * ((config.width - 2 * sideMargin) * LINE_FILL - boxPadding)) / fontSize,
  });
  const clusters = pages.map(clusterWords);
  const clockMs = (): number => (parent.frame() * 1000) / config.fps - (props.offsetMs ?? 0);
  const shownIndex = (): number => captionPageAt(pages, clockMs());
  const shownClusters = (): WordSlot[][] => {
    const index = shownIndex();
    return index < 0 ? [] : clusters[index];
  };
  const rightToLeft = (): boolean => {
    const index = shownIndex();
    return index >= 0 && startsRightToLeft(pages[index].words);
  };

  const caseStyle: ViewStyle = {
    ...(preset.uppercase ? { textTransform: "uppercase" as const } : {}),
    ...(style === null && preset.letterSpacing > 0 ? { letterSpacing: points(preset.letterSpacing) } : {}),
    ...(style !== null && style.tracking !== 0 ? { letterSpacing: Math.round(style.tracking * fontSize * 100) / 100 } : {}),
  };
  const resting = (): ViewStyle => ({
    color: mode === "karaoke" ? preset.upcomingColor : preset.color,
    fontSize,
    fontWeight: preset.fontWeight as ViewStyle["fontWeight"],
    ...(style === null ? {} : { fontFamily: style.fontFamily }),
    maxWidth: "100%",
    textShadow: preset.shadow,
    ...caseStyle,
    ...props.wordStyle,
  });
  const activeWord = (): ViewStyle => ({
    ...resting(),
    color: boxed ? preset.accentText : preset.activeColor,
    ...(boxed ? { textShadow: "none" } : {}),
    ...(style !== null && !boxed && style.activeUnderlineColor !== ""
      ? { textDecorationLine: "underline" as const, textDecorationColor: style.activeUnderlineColor }
      : {}),
    ...props.activeStyle,
  });
  const spokenWord = (): ViewStyle => ({ ...resting(), ...props.spokenStyle });
  const upcomingWord = (): ViewStyle => ({
    ...resting(),
    ...(style !== null && mode !== "karaoke" ? { color: style.upcomingColor } : {}),
    ...(style === null && preset.tintUpcoming && mode !== "karaoke" ? { color: preset.upcomingColor } : {}),
    ...props.upcomingStyle,
  });
  const hasCard = style !== null || preset.cardBg !== undefined;
  const radius = points(style !== null ? Math.min(style.cardRadius, 60) : (preset.cardRadius ?? 16));
  const cardEdge: ViewStyle =
    style !== null
      ? {
          backgroundColor: style.cardBg,
          borderColor: style.cardBorder,
          borderWidth: Math.max(1, points(2)),
          ...(style.cardShadow === "none" ? {} : { boxShadow: style.cardShadow }),
        }
      : preset.cardBg !== undefined
        ? {
            backgroundColor: preset.cardBg,
            borderColor: preset.cardBorder,
            borderWidth: 1,
            ...(preset.cardShadow !== undefined && preset.cardShadow !== "none" ? { boxShadow: preset.cardShadow } : {}),
          }
        : {};
  const box: ViewStyle = {
    paddingHorizontal: points(BOX_PADDING),
    paddingVertical: points(4),
    borderRadius: radius,
    borderCurve: "continuous",
  };
  const chip: ViewStyle = mode === "pill" ? (hasCard ? cardEdge : { backgroundColor: preset.chip }) : {};
  const card = (): ViewStyle => ({
    ...cardEdge,
    display: shownIndex() < 0 ? "none" : "flex",
    maxWidth: "100%",
    borderRadius: radius,
    borderCurve: "continuous",
    paddingHorizontal: points(28),
    paddingVertical: points(16),
  });
  const joinedBox: ViewStyle = { ...box, paddingHorizontal: 0 };
  const clusterBox: ViewStyle = { ...CLUSTER, ...box, ...chip };
  const accentFill = (opacity: number): ViewStyle => ({
    position: "absolute",
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
    borderRadius: radius,
    borderCurve: "continuous",
    backgroundColor: preset.accent,
    opacity,
  });
  const row: ViewStyle = { ...ROW, columnGap: points(boxed ? 8 : 20), rowGap: points(8) };
  const leftToRightRow: ViewStyle = { ...row, direction: "ltr" };
  const rightToLeftRow: ViewStyle = { ...row, direction: "rtl" };

  const modeStyle = (current: WordFrame): ViewStyle => {
    if (mode === "word") {
      return {
        display: current.active ? "flex" : "none",
        scale: 0.9 + 0.1 * easeOut(current.elapsedMs, WORD_POP_MS),
      };
    }
    if (mode === "reveal") {
      const shown = easeOut(current.elapsedMs, REVEAL_MS);
      return { opacity: shown, translate: [0, (1 - shown) * REVEAL_RISE_EM * fontSize] };
    }
    if (mode === "pop") {
      const progress = Math.min(1, Math.max(0, current.elapsedMs / POP_MS));
      return { scale: 1 + (POP_PEAK - 1) * Math.sin(Math.PI * progress) };
    }
    return {};
  };

  const wordNode = (slot: WordSlot, joined: boolean): JSX.Element => {
    const frame = (): WordFrame => wordFrame(slot.page, slot.index, clockMs());
    if (props.renderWord !== undefined) {
      return props.renderWord(slot.word, {
        index: slot.index,
        active: () => frame().active,
        spoken: () => frame().spoken,
        upcoming: () => frame().upcoming,
        progress: () => frame().progress,
        elapsedMs: () => frame().elapsedMs,
        speaker: slot.word.speaker,
        metadata: slot.word.metadata,
      });
    }
    const textStyle = (): ViewStyle => {
      const current = frame();
      const emphasis = (boxed ? current.accent >= 0.5 : current.active) ? activeWord() : current.spoken ? spokenWord() : upcomingWord();
      return { ...emphasis, ...modeStyle(current) };
    };
    if (mode === "karaoke") {
      const direction = startsRightToLeft(slot.page.words) ? "270deg" : "90deg";
      const baseStyle = (): ViewStyle => ({ ...resting(), ...(frame().upcoming ? props.upcomingStyle : {}) });
      const fill = (): ViewStyle => {
        const current = frame();
        const percent = current.progress * 100;
        return {
          ...resting(),
          color: preset.activeColor,
          ...props.activeStyle,
          ...(current.spoken ? props.spokenStyle : {}),
          textShadow: "none",
          position: "absolute",
          left: 0,
          top: 0,
          display: percent > 0 ? "flex" : "none",
          maskImage: `linear-gradient(${direction}, #000 ${percent}%, rgba(0, 0, 0, 0) ${percent + MASK_EDGE_PERCENT}%)`,
        };
      };
      return (
        <View>
          <Text style={baseStyle()}>{slot.word.text}</Text>
          <Text style={fill()}>{slot.word.text}</Text>
        </View>
      );
    }
    if (boxed) {
      return (
        <View style={joined ? joinedBox : { ...box, ...chip }}>
          <View style={accentFill(accentAlpha(slot.page, slot.index, clockMs()))} />
          <Text style={textStyle()}>{slot.word.text}</Text>
        </View>
      );
    }
    return <Text style={textStyle()}>{slot.word.text}</Text>;
  };

  const words = (
    <View style={rightToLeft() ? rightToLeftRow : leftToRightRow}>
      <Each of={shownClusters()}>
        {(cluster) =>
          cluster().length === 1 ? (
            wordNode(cluster()[0], false)
          ) : (
            <View style={boxed ? clusterBox : CLUSTER}>
              <Each of={cluster()}>{(slot) => wordNode(slot(), true)}</Each>
            </View>
          )
        }
      </Each>
    </View>
  );
  return !hasCard || mode === "pill" ? words : <View style={card()}>{words}</View>;
}

function pointsOf(config: { width: number; height: number }): (value: number) => number {
  const scale = Math.min(config.width, config.height);
  return (value) => Math.round((scale * value) / 1080);
}

function sameItems(before: readonly unknown[] | undefined, after: readonly unknown[]): boolean {
  return before !== undefined && before.length === after.length && before.every((item, index) => item === after[index]);
}

function captionThemeOf(given: StyleId | StylePreset | undefined): CaptionTheme | null {
  if (given !== undefined) return toCaptionTheme(given);
  const ambient = ambientStyle();
  return ambient === null ? null : toCaptionTheme(ambient);
}

function glassPresetFor(ambient: StylePreset | null): Preset {
  if (ambient === null) return PRESETS.glass;
  const hex = ambient.palette.accent;
  const r = Number.parseInt(hex.slice(1, 3), 16);
  const g = Number.parseInt(hex.slice(3, 5), 16);
  const b = Number.parseInt(hex.slice(5, 7), 16);
  const luma = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
  const alpha = luma > 0.45 ? 0.22 : 0.36;
  return { ...PRESETS.glass, accent: `rgba(${r}, ${g}, ${b}, ${alpha})` };
}

function presetOfStyle(style: CaptionTheme): Preset {
  return {
    fontSize: style.fontSize,
    fontWeight: style.fontWeight,
    color: style.spokenColor,
    shadow: "none",
    activeColor: style.activeColor,
    upcomingColor: style.upcomingColor,
    accent: style.activeBg,
    accentText: style.activeInk,
    chip: style.cardBg,
    uppercase: style.uppercase,
    letterSpacing: 0,
  };
}

function choose<T extends string>(value: T | undefined, options: readonly T[], fallback: T, prop: string): T {
  const chosen = value ?? fallback;
  if (!options.includes(chosen)) {
    throw new Error(`Captions: ${prop} "${chosen}" is not one of ${options.join(", ")}`);
  }
  return chosen;
}

function clusterWords(page: CaptionPage): WordSlot[][] {
  const clusters: WordSlot[][] = [];
  page.words.forEach((word, index) => {
    const slot: WordSlot = { page, index, word };
    const previous = page.words[index - 1];
    if (previous !== undefined && joins(previous, word)) {
      clusters[clusters.length - 1].push(slot);
    } else {
      clusters.push([slot]);
    }
  });
  return clusters;
}

function joins(before: CaptionWord, after: CaptionWord): boolean {
  if (after.spaceBefore !== undefined) return !after.spaceBefore;
  return JOINED_BEFORE.test(before.text) && JOINED_AFTER.test(after.text);
}

function wordFrame(page: CaptionPage, index: number, ms: number): WordFrame {
  const word = page.words[index];
  const active = captionWordAt(page.words, ms);
  return {
    active: index === active,
    spoken: index < active,
    upcoming: index > active,
    progress: Math.min(1, Math.max(0, (ms - word.startMs) / Math.max(1, word.endMs - word.startMs))),
    elapsedMs: ms - word.startMs,
    accent: accentAlpha(page, index, ms),
  };
}

function accentAlpha(page: CaptionPage, index: number, ms: number): number {
  const active = captionWordAt(page.words, ms);
  if (index === active) return easeOut(ms - page.words[index].startMs, ACCENT_FADE_MS);
  if (index === active - 1) return 1 - easeOut(ms - page.words[active].startMs, ACCENT_FADE_MS);
  return 0;
}

function easeOut(elapsedMs: number, durationMs: number): number {
  const progress = Math.min(1, Math.max(0, elapsedMs / durationMs));
  return 1 - (1 - progress) ** 3;
}

function emOf(text: string): number {
  let em = 0;
  for (const character of text) {
    if (WIDE.test(character)) em += 1;
    else if (/\s/.test(character)) em += GAP_EM;
    else if (UPPERCASE.test(character)) em += 0.85;
    else em += 0.6;
  }
  return em;
}

function lastStartedAt(items: { startMs: number }[], ms: number): number {
  let low = 0;
  let high = items.length - 1;
  let found = -1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    if (items[middle].startMs <= ms) {
      found = middle;
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  return found;
}
