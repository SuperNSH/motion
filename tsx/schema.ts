type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

type JsonObject = { [key: string]: Json };

type Read<T> = (value: unknown, path: string) => T;

type Common<T> = {
  readonly default?: T;
  readonly description?: string;
};

type StringOptions = Common<string> & {
  readonly minLength?: number;
  readonly maxLength?: number;
  readonly multiline?: boolean;
  readonly rows?: number;
};
type TextareaOptions = Omit<StringOptions, "multiline">;
type NumberOptions = Common<number> & { readonly min?: number; readonly max?: number; readonly integer?: boolean };
type ArrayOptions<T> = Common<T[]> & { readonly minItems?: number; readonly maxItems?: number };

export interface SchemaType<T, Optional extends boolean = false> {
  readonly optional: Optional;
  readonly fallback: { readonly value: T } | undefined;
  parse(value: unknown, path?: string): T;
  describe(): JsonObject;
}

interface FieldShape {
  readonly optional: boolean;
  describe(): JsonObject;
}

export type ObjectFields = { readonly [key: string]: FieldShape };

type OptionalKeys<F extends ObjectFields> = {
  [K in keyof F]-?: F[K] extends { readonly optional: true } ? K : never;
}[keyof F];

type Infer<S> = S extends SchemaType<infer T, boolean> ? T : never;

export type SchemaValue<F extends ObjectFields> = {
  [K in Exclude<keyof F, OptionalKeys<F>>]: Infer<F[K]>;
} & {
  [K in OptionalKeys<F>]?: Infer<F[K]>;
};

const DEFAULT_PATH = "props";
const HEX_COLOR = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const NAMED_COLORS = new Set(
  `
  transparent aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue
  blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson
  cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta
  darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue darkslategray
  darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey dodgerblue firebrick
  floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow grey
  honeydew hotpink indianred indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon
  lightblue lightcoral lightcyan lightgoldenrodyellow lightgray lightgreen lightgrey lightpink
  lightsalmon lightseagreen lightskyblue lightslategray lightslategrey lightsteelblue lightyellow
  lime limegreen linen magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple
  mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred midnightblue
  mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab orange orangered orchid
  palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru pink plum
  powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown seagreen
  seashell sienna silver skyblue slateblue slategray slategrey snow springgreen steelblue tan teal
  thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen
  `.trim().split(/\s+/),
);

function show(value: unknown): string {
  if (value === null) return "null";
  if (value === undefined) return "nothing";
  if (typeof value === "string") return JSON.stringify(value.length > 60 ? `${value.slice(0, 57)}...` : value);
  if (Array.isArray(value)) return "an array";
  if (typeof value === "object") return "an object";
  return String(value);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isSchemaType(value: unknown): value is SchemaType<unknown, boolean> {
  return isRecord(value) && typeof value.parse === "function" && typeof value.describe === "function";
}

function checkOptions(label: string, options: unknown): void {
  if (!isRecord(options)) throw new Error(`${label} takes an options object, got ${show(options)}`);
  if (options.description !== undefined && typeof options.description !== "string") {
    throw new Error(`${label} description must be a string, got ${show(options.description)}`);
  }
}

function checkWholeCount(label: string, name: string, count: number | undefined): void {
  if (count !== undefined && (!Number.isInteger(count) || count < 0)) {
    throw new Error(`${label} ${name} must be a whole number of at least 0, got ${show(count)}`);
  }
}

function checkRange(label: string, min: number | undefined, max: number | undefined): void {
  if (min !== undefined && max !== undefined && min > max) {
    throw new Error(`${label} minimum ${min} is above the maximum ${max}`);
  }
}

function rangeText(min: number | undefined, max: number | undefined): string {
  if (min !== undefined && max !== undefined) return `between ${min} and ${max}`;
  if (min !== undefined) return `at least ${min}`;
  return `at most ${max}`;
}

function checkDefault<T>(label: string, read: Read<T>, value: T): T {
  try {
    return read(value, `${label} default`);
  } catch (error) {
    throw new Error(`${label} default is not valid: ${error instanceof Error ? error.message : String(error)}`);
  }
}

function present(entries: { [key: string]: Json | undefined }): JsonObject {
  const kind: JsonObject = {};
  for (const [key, value] of Object.entries(entries)) {
    if (value !== undefined) kind[key] = value;
  }
  return kind;
}

function build<T>(label: string, kind: JsonObject, read: Read<T>, common: Common<T>): SchemaType<T, false> {
  const fallback = common.default === undefined ? undefined : { value: checkDefault(label, read, common.default) };
  const description = common.description;
  return {
    optional: false,
    fallback,
    parse: (value: unknown, path: string = DEFAULT_PATH): T => read(value, path),
    describe: (): JsonObject => ({
      ...kind,
      ...(description === undefined ? {} : { description }),
      ...(fallback === undefined ? {} : { default: fallback.value as Json }),
    }),
  };
}

function stringSchema(options: StringOptions = {}, label = "Schema.string"): SchemaType<string> {
  checkOptions(label, options);
  const { minLength, maxLength, multiline, rows } = options;
  checkWholeCount(label, "minLength", minLength);
  checkWholeCount(label, "maxLength", maxLength);
  checkRange(label, minLength, maxLength);
  if (multiline !== undefined && typeof multiline !== "boolean") {
    throw new Error(`${label} multiline must be true or false, got ${show(multiline)}`);
  }
  if (rows !== undefined && (!Number.isInteger(rows) || rows < 1)) {
    throw new Error(`${label} rows must be a whole number of at least 1, got ${show(rows)}`);
  }
  const lines = multiline === true || rows !== undefined ? true : undefined;
  const read: Read<string> = (value, path) => {
    if (typeof value !== "string") throw new Error(`${path} must be a string, got ${show(value)}`);
    if (minLength !== undefined && value.length < minLength) {
      throw new Error(`${path} must be at least ${minLength} characters long, got ${show(value)}`);
    }
    if (maxLength !== undefined && value.length > maxLength) {
      throw new Error(`${path} must be at most ${maxLength} characters long, got ${value.length}`);
    }
    return value;
  };
  return build(label, present({ type: "string", minLength, maxLength, multiline: lines, rows }), read, options);
}

function textareaSchema(options: TextareaOptions = {}): SchemaType<string> {
  return stringSchema({ ...options, multiline: true }, "Schema.textarea");
}

function numberSchema(options: NumberOptions = {}): SchemaType<number> {
  const label = "Schema.number";
  checkOptions(label, options);
  const { min, max, integer = false } = options;
  for (const [name, bound] of [["min", min], ["max", max]] as const) {
    if (bound !== undefined && !Number.isFinite(bound)) {
      throw new Error(`${label} ${name} must be a finite number, got ${show(bound)}`);
    }
  }
  checkRange(label, min, max);
  const read: Read<number> = (value, path) => {
    if (typeof value !== "number" || !Number.isFinite(value)) {
      throw new Error(`${path} must be a finite number, got ${show(value)}`);
    }
    if (integer && !Number.isInteger(value)) throw new Error(`${path} must be a whole number, got ${value}`);
    if ((min !== undefined && value < min) || (max !== undefined && value > max)) {
      throw new Error(`${path} must be ${rangeText(min, max)}, got ${value}`);
    }
    return value;
  };
  return build(
    label,
    present({ type: "number", min, max, integer }),
    read,
    options,
  );
}

function booleanSchema(options: Common<boolean> = {}): SchemaType<boolean> {
  checkOptions("Schema.boolean", options);
  const read: Read<boolean> = (value, path) => {
    if (typeof value !== "boolean") throw new Error(`${path} must be true or false, got ${show(value)}`);
    return value;
  };
  return build("Schema.boolean", { type: "boolean" }, read, options);
}

function enumSchema<V extends string>(values: readonly V[], options: Common<V> = {}): SchemaType<V> {
  const label = "Schema.enum";
  checkOptions(label, options);
  if (!Array.isArray(values) || values.length === 0) {
    throw new Error(`${label} takes a non-empty array of strings, got ${show(values)}`);
  }
  for (const value of values) {
    if (typeof value !== "string") throw new Error(`${label} values must be strings, got ${show(value)}`);
  }
  if (new Set(values).size !== values.length) throw new Error(`${label} values must be distinct`);
  const read: Read<V> = (value, path) => {
    if (typeof value !== "string" || !values.includes(value as V)) {
      const allowed = values.map((choice) => JSON.stringify(choice)).join(", ");
      throw new Error(`${path} must be one of ${allowed}, got ${show(value)}`);
    }
    return value as V;
  };
  return build(label, { type: "enum", values: [...values] }, read, options);
}

const CSS_COLOR_FUNCTIONS = new Set(["rgb", "rgba", "hsl", "hsla", "oklab", "oklch", "color-mix"]);
const MIX_SPACES = new Set(["srgb", "srgb-linear", "xyz", "xyz-d65", "xyz-d50", "oklab", "oklch", "hsl"]);
const HUE_SPACES = new Set(["oklch", "hsl"]);
const HUE_METHODS = new Set(["shorter", "longer", "increasing", "decreasing"]);
const NUMBER = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i;
const HUE_UNIT = /(?:deg|grad|rad|turn)$/;

function splitTopLevel(text: string): string[] | null {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  for (let index = 0; index < text.length; index++) {
    const character = text[index];
    if (character === "(") depth++;
    else if (character === ")" && --depth < 0) return null;
    else if (character === "," && depth === 0) {
      parts.push(text.slice(start, index).trim());
      start = index + 1;
    }
  }
  if (depth !== 0) return null;
  parts.push(text.slice(start).trim());
  return parts;
}

function parseNumber(text: string): number | undefined {
  if (!NUMBER.test(text)) return undefined;
  const value = Math.fround(Number(text));
  return Number.isFinite(value) ? value : undefined;
}

function isNumberOrPercent(text: string): boolean {
  return (text.endsWith("%") ? parseNumber(text.slice(0, -1)) : parseNumber(text)) !== undefined;
}

function isHue(text: string): boolean {
  const unit = HUE_UNIT.exec(text)?.[0] ?? "";
  return parseNumber(text.slice(0, text.length - unit.length)) !== undefined;
}

function parsePercent(text: string): number | undefined {
  if (!text.endsWith("%")) return undefined;
  const percent = parseNumber(text.slice(0, -1));
  return percent !== undefined && percent >= 0 && percent <= 100 ? percent / 100 : undefined;
}

function colorChannels(args: string): [string, string, string] | undefined {
  const slash = args.indexOf("/");
  const main = slash === -1 ? args : args.slice(0, slash);
  const alpha = slash === -1 ? undefined : args.slice(slash + 1).trim();
  const parts = main.includes(",")
    ? main.split(",").map((part) => part.trim())
    : main.split(/\s+/).filter((part) => part !== "");
  if (parts.length === 3 && (alpha === undefined || isNumberOrPercent(alpha))) {
    return [parts[0], parts[1], parts[2]];
  }
  if (parts.length === 4 && alpha === undefined && isNumberOrPercent(parts[3])) {
    return [parts[0], parts[1], parts[2]];
  }
  return undefined;
}

function hasValidChannels(name: string, channels: [string, string, string]): boolean {
  const [first, second, third] = channels;
  if (name === "hsl" || name === "hsla") return isHue(first) && isNumberOrPercent(second) && isNumberOrPercent(third);
  if (name === "oklch") return isNumberOrPercent(first) && isNumberOrPercent(second) && isHue(third);
  return isNumberOrPercent(first) && isNumberOrPercent(second) && isNumberOrPercent(third);
}

function splitWords(text: string): string[] {
  const words: string[] = [];
  let depth = 0;
  let start = -1;
  for (let index = 0; index < text.length; index++) {
    const character = text[index];
    if (character === "(") {
      depth++;
      if (start === -1) start = index;
    } else if (character === ")") {
      depth--;
    } else if (depth === 0 && /\s/.test(character)) {
      if (start !== -1) words.push(text.slice(start, index));
      start = -1;
    } else if (start === -1) {
      start = index;
    }
  }
  if (start !== -1) words.push(text.slice(start));
  return words;
}

function isMixMethod(text: string): boolean {
  const words = text.trim().toLowerCase().split(/\s+/).filter((word) => word !== "");
  if (words.length < 2 || words[0] !== "in" || !MIX_SPACES.has(words[1])) return false;
  const rest = words.slice(2);
  if (rest.length === 0) return true;
  return rest.length === 2 && HUE_SPACES.has(words[1]) && HUE_METHODS.has(rest[0]) && rest[1] === "hue";
}

function parseMixPart(text: string): { readonly percent: number | undefined } | undefined {
  const words = splitWords(text);
  if (words.length === 1) return isCssColor(words[0]) ? { percent: undefined } : undefined;
  if (words.length !== 2) return undefined;
  const [first, second] = words;
  const [percentWord, colorWord] = first.endsWith("%") ? [first, second] : [second, first];
  const percent = parsePercent(percentWord);
  return percent !== undefined && isCssColor(colorWord) ? { percent } : undefined;
}

function isColorMix(args: string): boolean {
  const parts = splitTopLevel(args);
  if (parts === null || parts.length !== 3 || !isMixMethod(parts[0])) return false;
  const first = parseMixPart(parts[1]);
  const second = parseMixPart(parts[2]);
  if (first === undefined || second === undefined) return false;
  return first.percent === undefined || second.percent === undefined || first.percent + second.percent > 0;
}

function isCssColor(value: string): boolean {
  const text = value.trim();
  if (HEX_COLOR.test(text) || NAMED_COLORS.has(text.toLowerCase())) return true;
  const open = text.indexOf("(");
  if (open === -1 || !text.endsWith(")")) return false;
  const name = text.slice(0, open).trim().toLowerCase();
  if (!CSS_COLOR_FUNCTIONS.has(name)) return false;
  const args = text.slice(open + 1, -1);
  if (name === "color-mix") return isColorMix(args);
  const channels = colorChannels(args);
  return channels !== undefined && hasValidChannels(name, channels);
}

function colorSchema(options: Common<string> = {}): SchemaType<string> {
  checkOptions("Schema.color", options);
  const read: Read<string> = (value, path) => {
    if (typeof value !== "string" || !isCssColor(value)) {
      throw new Error(`${path} must be a CSS color such as #38bdf8, rgb(56 189 248) or tomato, got ${show(value)}`);
    }
    return value;
  };
  return build("Schema.color", { type: "color" }, read, options);
}

function arraySchema<T>(item: SchemaType<T, false>, options: ArrayOptions<T> = {}): SchemaType<T[]> {
  const label = "Schema.array";
  checkOptions(label, options);
  if (!isSchemaType(item)) throw new Error(`${label} takes an item schema such as Schema.string(), got ${show(item)}`);
  const { minItems, maxItems } = options;
  checkWholeCount(label, "minItems", minItems);
  checkWholeCount(label, "maxItems", maxItems);
  checkRange(label, minItems, maxItems);
  const read: Read<T[]> = (value, path) => {
    if (!Array.isArray(value)) throw new Error(`${path} must be an array, got ${show(value)}`);
    if (minItems !== undefined && value.length < minItems) {
      throw new Error(`${path} must have at least ${minItems} items, got ${value.length}`);
    }
    if (maxItems !== undefined && value.length > maxItems) {
      throw new Error(`${path} must have at most ${maxItems} items, got ${value.length}`);
    }
    return value.map((element, index) => item.parse(element, `${path}[${index}]`));
  };
  return build(
    label,
    present({ type: "array", items: item.describe(), minItems, maxItems }),
    read,
    options,
  );
}

function objectSchema<F extends ObjectFields>(fields: F, options: Common<SchemaValue<F>> = {}): SchemaType<SchemaValue<F>> {
  const label = "Schema.object";
  checkOptions(label, options);
  if (!isRecord(fields)) throw new Error(`${label} takes an object of Schema.* fields, got ${show(fields)}`);
  const schemas: Record<string, SchemaType<unknown, boolean>> = {};
  const properties: JsonObject = {};
  for (const name of Object.keys(fields)) {
    const field: unknown = fields[name];
    if (!isSchemaType(field)) throw new Error(`${label} field ${name} is not a Schema.* value, got ${show(field)}`);
    schemas[name] = field;
    properties[name] = { ...field.describe(), required: !field.optional && field.fallback === undefined };
  }
  const read: Read<SchemaValue<F>> = (value, path) => {
    if (!isRecord(value)) throw new Error(`${path} must be an object, got ${show(value)}`);
    const out: Record<string, unknown> = { ...value };
    for (const name of Object.keys(schemas)) {
      const field = schemas[name];
      const fieldPath = `${path}.${name}`;
      const given = value[name];
      if (given !== undefined && given !== null) {
        out[name] = field.parse(given, fieldPath);
      } else if (field.fallback !== undefined) {
        out[name] = field.fallback.value;
      } else if (field.optional) {
        delete out[name];
      } else {
        throw new Error(`${fieldPath} is required`);
      }
    }
    return out as SchemaValue<F>;
  };
  return build(label, { type: "object", fields: properties }, read, options);
}

function optionalSchema<T>(inner: SchemaType<T, false>): SchemaType<T | undefined, true> {
  const label = "Schema.optional";
  if (!isSchemaType(inner)) throw new Error(`${label} takes a Schema.* value, got ${show(inner)}`);
  if (inner.fallback !== undefined) {
    throw new Error(`${label} cannot wrap a field with a default: a missing optional field has no value`);
  }
  return {
    optional: true,
    fallback: undefined,
    parse: (value: unknown, path: string = DEFAULT_PATH): T | undefined =>
      value === undefined ? undefined : inner.parse(value, path),
    describe: (): JsonObject => inner.describe(),
  };
}

export const Schema = {
  string: stringSchema,
  textarea: textareaSchema,
  number: numberSchema,
  boolean: booleanSchema,
  enum: enumSchema,
  color: colorSchema,
  array: arraySchema,
  object: objectSchema,
  optional: optionalSchema,
};
