import { host, signal } from "nsh";
import { isLive } from "./host";

const entries = new Map<string, () => unknown>();

/** Asks the renderer for something only native code can answer; rejects in a live app, which has no renderer. */
export async function kitCall<T>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  if (isLive()) throw new Error(`${name} needs the renderer: it has no value in a live app`);
  return (await host.call("nsh-motion:kit", { fn: name, args })) as T;
}

/**
 * The answer to `kitCall` as an accessor. A render has it before it paints the frame that asked; a live app keeps
 * `fallback`. A question that fails ends the render. Read it in JSX. The same question is asked once.
 */
export function useKit<T>(name: string, args: Record<string, unknown>, fallback: T): () => T {
  if (isLive()) return () => fallback;
  const key = JSON.stringify([name, args]);
  let entry = entries.get(key);
  if (entry === undefined) {
    const value = signal<unknown>(undefined);
    entry = value;
    entries.set(key, entry);
    kitCall(name, args).then(
      (answer) => value.set(answer),
      (reason: unknown) =>
        host.post("nsh-motion:cancel-render", { message: reason instanceof Error ? reason.message : String(reason) }),
    );
  }
  const found = entry;
  return () => {
    const answer = found();
    return answer === undefined ? fallback : (answer as T);
  };
}
