import { host, signal } from "nsh";
import { isLive } from "./host";

const entries = new Map<string, () => unknown>();

export async function kitCall<T>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  if (isLive()) throw new Error(`${name} needs the renderer: it has no value in a live app`);
  return (await host.call("supermotion:kit", { fn: name, args })) as T;
}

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
        host.post("supermotion:cancel-render", { message: reason instanceof Error ? reason.message : String(reason) }),
    );
  }
  const found = entry;
  return () => {
    const answer = found();
    return answer === undefined ? fallback : (answer as T);
  };
}

export async function readGzipText(assetPath: string): Promise<string> {
  if (typeof assetPath !== "string" || assetPath.length === 0) {
    throw new Error(`readGzipText: assetPath must be a non-empty string, got ${JSON.stringify(assetPath)}`);
  }
  return kitCall<string>("read-gzip-text", { src: assetPath });
}

export function useGzipText(assetPath: string): () => string | null {
  if (typeof assetPath !== "string" || assetPath.length === 0) {
    throw new Error(`useGzipText: assetPath must be a non-empty string, got ${JSON.stringify(assetPath)}`);
  }
  return useKit<string | null>("read-gzip-text", { src: assetPath }, null);
}
