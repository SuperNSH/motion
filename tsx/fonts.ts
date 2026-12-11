import { signal } from "nsh";
import { isLive } from "./host";
import { kitCall } from "./kit";
import { cancelRender, continueRender, delayRender } from "./index";

export type FontOptions = {
  weights?: number[];
  italic?: boolean;
};

type FontAnswer = { family: string; source: string; files?: number };

const requests = new Map<string, () => string>();

function familyOf(component: string, family: unknown): string {
  if (typeof family !== "string" || family.trim().length === 0) {
    throw new Error(`${component}: family must be a font family name, got ${JSON.stringify(family)}`);
  }
  return family.trim();
}

function fontArgs(component: string, family: string, options: FontOptions): Record<string, unknown> {
  const weights = options.weights ?? [400];
  if (!Array.isArray(weights) || weights.length === 0) {
    throw new Error(`${component}: weights must list at least one weight, got ${JSON.stringify(weights)}`);
  }
  for (const weight of weights) {
    if (!Number.isInteger(weight) || weight < 1 || weight > 1000) {
      throw new Error(`${component}: weights must be whole numbers from 1 to 1000, got ${weight}`);
    }
  }
  const italic = options.italic ?? false;
  if (typeof italic !== "boolean") {
    throw new Error(`${component}: italic must be true or false, got ${JSON.stringify(italic)}`);
  }
  return { family, weights, italic };
}

function registration(call: string, args: Record<string, unknown>, fallback: string): () => string {
  if (isLive()) return () => fallback;
  const key = JSON.stringify([call, args]);
  const known = requests.get(key);
  if (known !== undefined) return known;
  const family = signal<string>(fallback);
  const read = () => family();
  requests.set(key, read);
  const handle = delayRender(`${call} ${JSON.stringify(args)}`);
  kitCall<FontAnswer>(call, args).then(
    (answer) => {
      family.set(answer.family);
      continueRender(handle);
    },
    (reason: unknown) => cancelRender(reason instanceof Error ? reason.message : String(reason)),
  );
  return read;
}

export function loadFont(family: string, options: FontOptions = {}): string {
  const name = familyOf("loadFont", family);
  registration("font-load", fontArgs("loadFont", name, options), name);
  return name;
}

export function useFont(family: string, options: FontOptions = {}): () => string {
  const name = familyOf("useFont", family);
  return registration("font-load", fontArgs("useFont", name, options), name);
}

export function loadFontFile(src: string): () => string {
  if (typeof src !== "string" || src.length === 0) {
    throw new Error(`loadFontFile: src must be a file path, an asset URL or a remote URL, got ${JSON.stringify(src)}`);
  }
  return registration("font-file", { src }, "");
}
