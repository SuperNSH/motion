export type Rgba = [number, number, number, number];

const HEX_COLOR = /^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/;
const FUNCTION_COLOR = /^rgba?\((.*)\)$/;
const NUMBER_TEXT = /^[+-]?(\d+\.?\d*|\.\d+)$/;

export function parseColor(text: string, component: string): Rgba {
  const value = text.trim().toLowerCase();
  if (value === "transparent") return [0, 0, 0, 0];
  const hex = HEX_COLOR.exec(value);
  if (hex) {
    const digits = hex[1].length <= 4 ? [...hex[1]].map((digit) => digit + digit).join("") : hex[1];
    const byte = (at: number) => parseInt(digits.slice(at, at + 2), 16);
    return [byte(0), byte(2), byte(4), digits.length === 8 ? byte(6) / 255 : 1];
  }
  const functional = FUNCTION_COLOR.exec(value);
  if (functional) {
    const parts = functional[1].split(",").map((part) => part.trim());
    if ((parts.length === 3 || parts.length === 4) && parts.every((part) => NUMBER_TEXT.test(part))) {
      const [r, g, b] = parts.slice(0, 3).map(Number);
      const a = parts.length === 4 ? Number(parts[3]) : 1;
      if ([r, g, b].every((channel) => channel >= 0 && channel <= 255) && a >= 0 && a <= 1) return [r, g, b, a];
    }
  }
  throw new Error(
    `${component}: unknown color "${text}"; supported: #rgb, #rgba, #rrggbb, #rrggbbaa, rgb(r, g, b), rgba(r, g, b, a), transparent`,
  );
}
