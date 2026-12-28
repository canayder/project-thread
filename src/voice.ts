import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

export type VoiceState =
  | { is: "off" | "starting" | "listening" | "finishing" | "ready" }
  /** The model has to be fetched first. The size is in bytes. */
  | { is: "offered"; size: number; failed: boolean }
  | { is: "fetching"; percent: number }
  | { is: "problem"; text: string };

type Heard =
  | { kind: "listening"; session: number }
  | { kind: "words"; session: number; text: string }
  | { kind: "ended"; session: number; problem: string | null };

type Fetching = { kind: "progress"; percent: number } | { kind: "done" } | { kind: "failed" };

/** Letting go after this long ends it. After a shorter press it goes on until the next one. */
const HOLD = 400;
/** Quitting doesn't wait longer than this for the last words. */
const PATIENCE = 5000;

/**
 * How words from the microphone go between the text around them. They arrive with a space in
 * front. The caret goes `caret` characters after where they start.
 */
export function fit(before: string, words: string, after: string) {
  const text = !before || /\s$/.test(before) ? words.trimStart() : words;
  // The space stays behind the caret, because the next piece may belong to the same word.
  const apart = text && /^[\p{L}\p{N}]/u.test(after) ? " " : "";
  return { insert: text + apart, caret: text.length };
}

/**
 * Notes by voice. Words go to whatever `target` gave when the microphone was opened, also when
 * they arrive after someone has moved on.
 */
export function useVoice<Target>(
  target: () => Target,
  write: (to: Target, words: string) => void,
) {
  const [state, setState] = useState<VoiceState>({ is: "off" });
  const latest = useRef(state);
  const sessions = useRef(new Map<number, Target>());
  const current = useRef(0);
  const pressedAt = useRef<number | null>(null);
  const size = useRef(0);
  const waiting = useRef<(() => void)[]>([]);

  const change = useCallback((next: VoiceState) => {
    latest.current = next;
    setState(next);
  }, []);

  const end = useCallback((session: number) => {
    sessions.current.delete(session);
    if (sessions.current.size === 0) waiting.current.splice(0).forEach((done) => done());
  }, []);

  const start = useCallback(() => {
    const session = ++current.current;
    sessions.current.set(session, target());
    pressedAt.current = performance.now();
    change({ is: "starting" });
    invoke<number | null>("start_listening", { session })
      .then((missing) => {
        if (missing === null) return;
        end(session);
        size.current = missing;
        if (session === current.current) change({ is: "offered", size: missing, failed: false });
      })
      .catch((reason: unknown) => {
        end(session);
        change({ is: "problem", text: String(reason) });
      });
  }, [change, end, target]);

  const stop = useCallback(() => {
    pressedAt.current = null;
    const { is } = latest.current;
    if (is !== "starting" && is !== "listening") return;
    change({ is: "finishing" });
    void invoke("stop_listening", { session: current.current });
  }, [change]);

  const fetchModel = useCallback(() => {
    change({ is: "fetching", percent: 0 });
    void invoke("fetch_speech");
  }, [change]);

  const press = useCallback(() => {
    const { is } = latest.current;
    if (is === "fetching") return;
    if (is === "offered") fetchModel();
    else if (is === "starting" || is === "listening") stop();
    else start();
  }, [fetchModel, start, stop]);

  const release = useCallback(() => {
    const held = pressedAt.current !== null && performance.now() - pressedAt.current >= HOLD;
    pressedAt.current = null;
    if (held) stop();
  }, [stop]);

  /** The page is changing. Words still on their way go to the note they were said for. */
  const leave = useCallback(() => {
    stop();
    const { is } = latest.current;
    if (is === "offered" || is === "ready" || is === "problem") change({ is: "off" });
  }, [change, stop]);

  /** Stops and throws away what is still on its way. */
  const discard = useCallback(() => {
    sessions.current.clear();
    leave();
  }, [leave]);

  /** Stops, and waits for the last words. */
  const settle = useCallback(async () => {
    stop();
    if (sessions.current.size === 0) return;
    await new Promise<void>((done) => {
      waiting.current.push(done);
      window.setTimeout(done, PATIENCE);
    });
  }, [stop]);

  useEffect(() => {
    const listeners = [
      listen<Heard>("voice", ({ payload: heard }) => {
        const { session } = heard;
        const { is } = latest.current;
        const newest = session === current.current;
        if (heard.kind === "listening") {
          if (newest && is === "starting") change({ is: "listening" });
        } else if (heard.kind === "words") {
          const to = sessions.current.get(session);
          if (to !== undefined) write(to, heard.text);
        } else {
          end(session);
          if (newest && (is === "starting" || is === "listening" || is === "finishing")) {
            change(heard.problem ? { is: "problem", text: heard.problem } : { is: "off" });
          }
        }
      }),
      listen<Fetching>("speech-model", ({ payload: fetching }) => {
        if (fetching.kind === "progress") change({ is: "fetching", percent: fetching.percent });
        else if (fetching.kind === "done") change({ is: "ready" });
        else change({ is: "offered", size: size.current, failed: true });
      }),
    ];
    return () => listeners.forEach((listener) => void listener.then((off) => off()));
  }, [change, end, write]);

  return useMemo(
    () => ({ state, press, release, leave, discard, settle }),
    [discard, leave, press, release, settle, state],
  );
}
