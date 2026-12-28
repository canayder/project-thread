import { invoke } from "@tauri-apps/api/core";
import { flushSync } from "react-dom";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { boxAt } from "./boxes";
import Canvas from "./Canvas";
import { editFor, hintFor, type Edit } from "./lists";
import type { CanvasData } from "./scene";
import { shortcutFrom } from "./shortcut";

type Note = { id: number; content: string };

/** What the app was left like, and what it was started for. */
type Start = { note: number | null; pinned: boolean; taken: string | null; transparency: number };

type Reminder = { id: number; text: string };

/** The note being written. It has no id until its first save. */
type Page = { id: number | null; text: string; saved: string };

const SAVE_DELAY = 300;
const MATCH_DELAY = 80;
/** In percent. Any more and the text gets hard to read. */
const MOST_TRANSPARENT = 70;

const blankPage = (): Page => ({ id: null, text: "", saved: "" });
const pageOf = (note: Note): Page => ({ id: note.id, text: note.content, saved: note.content });
const firstLine = (content: string) => content.trim().split("\n", 1)[0].replace(/^[☐☑•] +/, "");

/** Changes the text the way typing does, so that Ctrl+Z takes it back. */
function type(element: HTMLTextAreaElement, { from, to, insert }: Edit) {
  element.focus();
  element.setSelectionRange(from, to);
  document.execCommand(insert ? "insertText" : "delete", false, insert);
}

export default function App() {
  const editor = useRef<HTMLTextAreaElement>(null);
  const page = useRef<Page>(blankPage());
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const [text, setText] = useState("");
  const [matches, setMatches] = useState<Note[]>([]);
  const [reminders, setReminders] = useState<Reminder[]>([]);
  const [hint, setHint] = useState<string | null>(null);
  const [pinned, setPinned] = useState(false);
  const [transparency, setTransparency] = useState(0);
  const [adjusting, setAdjusting] = useState(false);
  const [deletedId, setDeletedId] = useState<number | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [canvas, setCanvas] = useState<CanvasData | null>(null);
  const openingCanvas = useRef(false);

  /** Runs one change at a time, so a page's first save finishes before anything else needs its id. */
  const inOrder = useCallback(<T,>(action: () => Promise<T>): Promise<T> => {
    const result = queue.current.then(action);
    queue.current = result.catch(() => undefined);
    return result;
  }, []);

  const showReminders = useCallback(async () => {
    const { current } = page;
    const found =
      current.id === null ? [] : await invoke<Reminder[]>("reminders_of", { note: current.id });
    if (page.current === current) setReminders(found);
  }, []);

  const save = useCallback(
    (target: Page) =>
      inOrder(async () => {
        const content = target.text;
        if (content === target.saved) return;
        target.id = await invoke<number | null>("save_note", { id: target.id, content });
        target.saved = content;
        setError("");
        if (target === page.current) await showReminders();
      }),
    [inOrder, showReminders],
  );

  /** Shows what went wrong and leaves the text on the page. */
  const attempt = useCallback(async (action: () => Promise<unknown>) => {
    try {
      await action();
    } catch (reason) {
      setCanvas(null);
      setError(`That didn't work, and your text is still here. ${String(reason)}`);
      void invoke("show_window");
    }
  }, []);

  const open = useCallback((next: Page) => {
    // Catches anything typed while the last save was finishing.
    void attempt(() => save(page.current));
    page.current = next;
    // Drawn and focused at once, or a letter typed straight after a shortcut would be lost.
    flushSync(() => {
      setText(next.text);
      setMatches([]);
      setReminders([]);
      setHint(null);
      setAdjusting(false);
      setDeletedId(null);
      setError("");
      setCanvas(null);
    });
    void showReminders().catch(() => undefined);
    const element = editor.current;
    if (!element) return;
    element.focus();
    element.setSelectionRange(next.text.length, next.text.length);
    element.scrollTop = element.scrollHeight;
  }, [attempt, save, showReminders]);

  const putAway = useCallback(
    () =>
      attempt(async () => {
        await save(page.current);
        // Blank the page before hiding, so the next shortcut never flashes the old note.
        open(blankPage());
        setAsking(null);
        await invoke("hide_window");
      }),
    [attempt, open, save],
  );

  const newNote = useCallback(
    () =>
      attempt(async () => {
        await save(page.current);
        open(blankPage());
      }),
    [attempt, open, save],
  );

  const switchTo = useCallback(
    (find: () => Promise<Note | null>, otherwise?: () => void) =>
      attempt(async () => {
        await save(page.current);
        const note = await find();
        if (note) open(pageOf(note));
        else otherwise?.();
      }),
    [attempt, open, save],
  );

  /** Pulls back from the page to all notes. */
  const zoomOut = useCallback(async () => {
    if (openingCanvas.current) return;
    openingCanvas.current = true;
    await attempt(async () => {
      const from = page.current;
      await save(from);
      const notes = await invoke<CanvasData>("canvas");
      // The page may have been put away or switched in the meantime.
      if (page.current === from) setCanvas(notes);
    });
    openingCanvas.current = false;
  }, [attempt, save]);

  const openNote = useCallback(
    (id: number) => switchTo(() => invoke("read_note", { id })),
    [switchTo],
  );

  const cancelReminder = useCallback(
    (id: number) =>
      attempt(async () => {
        await invoke("cancel_reminder", { id });
        await showReminders();
      }),
    [attempt, showReminders],
  );

  const pin = useCallback(
    () =>
      attempt(async () => {
        await invoke("set_pinned", { pinned: !pinned });
        setPinned(!pinned);
      }),
    [attempt, pinned],
  );

  const openFromCanvas = useCallback(
    (id: number) => {
      if (id === page.current.id) open(page.current);
      else void switchTo(() => invoke("read_note", { id }), () => setCanvas(null));
    },
    [open, switchTo],
  );

  const deleteNote = useCallback(
    () =>
      attempt(async () => {
        await save(page.current);
        const target = page.current;
        const { id } = target;
        if (id === null || !target.text.trim()) return;
        await invoke("delete_note", { id });
        // Nothing left to save, or leaving the page would bring the note back.
        target.saved = target.text;
        open(blankPage());
        setDeletedId(id);
      }),
    [attempt, open, save],
  );

  const undoDelete = useCallback(
    (id: number) => switchTo(() => invoke("restore_note", { id })),
    [switchTo],
  );

  useEffect(() => {
    const current = page.current;
    const saving = window.setTimeout(() => void attempt(() => save(current)), SAVE_DELAY);
    let stale = false;
    const matching = window.setTimeout(() => {
      invoke<Note[]>("matching_notes", { text, exclude: current.id })
        .then((notes) => {
          // The page may have got its id while the search ran.
          if (!stale) setMatches(notes.filter((note) => note.id !== current.id));
        })
        .catch(() => undefined);
    }, MATCH_DELAY);
    return () => {
      stale = true;
      window.clearTimeout(saving);
      window.clearTimeout(matching);
    };
  }, [attempt, save, text]);

  useEffect(() => {
    const listeners = [
      listen("put-away", () => void putAway()),
      listen("new-note", () => void newNote()),
      listen<number>("open-note", ({ payload }) => void openNote(payload)),
      // One was shown or snoozed.
      listen("reminders", () => void showReminders()),
      listen("change-shortcut", () => {
        setCanvas(null);
        setAsking("Press a new shortcut");
      }),
      listen("quit", () =>
        attempt(async () => {
          await save(page.current);
          await invoke("quit");
        }),
      ),
    ];
    return () => listeners.forEach((listener) => void listener.then((stop) => stop()));
  }, [attempt, newNote, openNote, putAway, save, showReminders]);

  useEffect(() => {
    if (!canvas) return;
    // Notes find their groups in the background, which can finish while the canvas is open.
    let closed = false;
    const listener = listen("arranged", () => {
      invoke<CanvasData>("canvas")
        .then((notes) => {
          if (!closed) setCanvas(notes);
        })
        .catch(() => undefined);
    });
    return () => {
      closed = true;
      void listener.then((stop) => stop());
    };
  }, [canvas]);

  useEffect(() => {
    void invoke<Start>("page_ready").then(
      ({ note, pinned, taken, transparency }) => {
        setPinned(pinned);
        setTransparency(transparency);
        if (taken) setAsking(`Another app uses ${taken}. Press a new shortcut`);
        if (note !== null) void openNote(note);
      },
    );
  }, [openNote]);

  useEffect(() => {
    const focusEditor = () => {
      if (!canvas) editor.current?.focus();
    };
    // Ctrl with the wheel is also how a pinch on a touchpad arrives.
    const onWheel = (event: WheelEvent) => {
      if (canvas || !event.ctrlKey) return;
      event.preventDefault();
      if (event.deltaY > 0) void zoomOut();
    };
    window.addEventListener("wheel", onWheel, { passive: false });
    const saveNow = () => void attempt(() => save(page.current));
    window.addEventListener("focus", focusEditor);
    window.addEventListener("blur", saveNow);
    return () => {
      window.removeEventListener("wheel", onWheel);
      window.removeEventListener("focus", focusEditor);
      window.removeEventListener("blur", saveNow);
    };
  }, [attempt, canvas, save, zoomOut]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      const handle = (action: () => unknown) => {
        event.preventDefault();
        void action();
      };

      if (asking !== null) {
        if (event.key === "Escape") return handle(() => setAsking(null));
        const shortcut = shortcutFrom(event);
        return handle(() => {
          if (!shortcut) return;
          invoke("set_shortcut", { shortcut })
            .then(() => setAsking(null))
            .catch((reason: unknown) => setAsking(`${String(reason)} Press another`));
        });
      }

      if (event.isComposing) return;
      // With Caps Lock on, letters arrive as capitals.
      const key = event.key.toLowerCase();
      if (event.ctrlKey && !event.altKey && !event.shiftKey && key === "p") {
        return handle(() => event.repeat || pin());
      }
      if (canvas) {
        if (event.key === "Escape") return handle(() => open(page.current));
        if (event.ctrlKey && !event.altKey && key === "n") return handle(newNote);
        return;
      }
      if (event.key === "Escape" && adjusting) {
        return handle(() => {
          setAdjusting(false);
          editor.current?.focus();
        });
      }
      if (event.key === "Escape") return handle(putAway);

      if (event.altKey && !event.ctrlKey && !event.shiftKey) {
        if (event.key === "ArrowLeft") {
          return handle(() => switchTo(() => invoke("older_note", { id: page.current.id })));
        }
        if (event.key === "ArrowRight") {
          return handle(() =>
            switchTo(
              async () =>
                page.current.id === null ? null : invoke("newer_note", { id: page.current.id }),
              () => open(blankPage()),
            ),
          );
        }
      }

      // Alt is excluded because Ctrl+Alt types characters on many keyboard layouts.
      if (!event.ctrlKey || event.altKey || event.shiftKey) return;
      const match = matches[Number(event.key) - 1];
      if (match) return handle(() => switchTo(() => invoke("read_note", { id: match.id })));
      if (event.key === "-") return handle(zoomOut);
      if (key === "n") return handle(newNote);
      if (key === "d") return handle(deleteNote);
      if (key === "z" && deletedId !== null && !text) {
        return handle(() => undoDelete(deletedId));
      }
    }

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [adjusting, asking, canvas, deleteNote, deletedId, matches, newNote, open, pin, putAway, switchTo, text, undoDelete, zoomOut]);

  return (
    <main
      className="page"
      style={{ "--solid": `${100 - transparency}%` } as CSSProperties}
    >
      {canvas && <Canvas current={page.current.id} data={canvas} onOpen={openFromCanvas} />}

      <div className="handle" data-tauri-drag-region>
        <button
          aria-label="Close"
          className="close"
          onClick={() => void putAway()}
          tabIndex={-1}
          type="button"
        >
          <svg aria-hidden="true" height="10" viewBox="0 0 10 10" width="10">
            <path d="M1 1l8 8M9 1L1 9" stroke="currentColor" strokeLinecap="round" />
          </svg>
        </button>
        <button
          aria-label="Keep on top"
          aria-pressed={pinned}
          className="pin"
          onClick={() => void pin()}
          tabIndex={-1}
          title={pinned ? "Stop keeping on top (Ctrl+P)" : "Keep on top (Ctrl+P)"}
          type="button"
        >
          <svg aria-hidden="true" height="14" viewBox="0 0 14 14" width="14">
            <path
              d="M4.5 1.5h5M5.5 1.5v4L3.5 8.5h7l-2-3v-4"
              fill={pinned ? "currentColor" : "none"}
              stroke="currentColor"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <path d="M7 8.5v4" stroke="currentColor" strokeLinecap="round" />
          </svg>
        </button>
        {!canvas && (
          <button
            aria-label="Transparency"
            aria-pressed={adjusting}
            className="clear"
            onClick={() => setAdjusting(!adjusting)}
            tabIndex={-1}
            title="Transparency"
            type="button"
          >
            <svg aria-hidden="true" height="12" viewBox="0 0 12 12" width="12">
              <circle cx="6" cy="6" fill="none" r="5" stroke="currentColor" />
              <path d="M6 1a5 5 0 0 1 0 10z" fill="currentColor" />
            </svg>
          </button>
        )}
        {!canvas && (
          <button
            aria-label="All notes"
            className="all"
            onClick={() => void zoomOut()}
            tabIndex={-1}
            title="All notes (Ctrl+-)"
            type="button"
          >
            <svg aria-hidden="true" fill="currentColor" height="12" viewBox="0 0 12 12" width="12">
              <rect height="4.5" rx="1" width="4.5" x="0.5" y="0.5" />
              <rect height="4.5" rx="1" width="4.5" x="7" y="0.5" />
              <rect height="4.5" rx="1" width="4.5" x="0.5" y="7" />
              <rect height="4.5" rx="1" width="4.5" x="7" y="7" />
            </svg>
          </button>
        )}
        <button
          aria-label="New note"
          className="new"
          onClick={() => void newNote()}
          tabIndex={-1}
          title="New note (Ctrl+N)"
          type="button"
        >
          <svg aria-hidden="true" height="12" viewBox="0 0 12 12" width="12">
            <path d="M6 1v10M1 6h10" stroke="currentColor" strokeLinecap="round" />
          </svg>
        </button>
      </div>

      <textarea
        aria-hidden={canvas !== null}
        aria-label="Note"
        autoFocus
        onChange={(event) => {
          page.current.text = event.target.value;
          setText(event.target.value);
          setAdjusting(false);
          setHint(hintFor(event.target.value, event.target.selectionStart));
        }}
        onClick={({ clientX, clientY, currentTarget: element }) => {
          const box = boxAt(element, clientX, clientY);
          if (box === null) return;
          type(element, { from: box, to: box + 1, insert: element.value[box] === "☐" ? "☑" : "☐" });
          // Ready to go on writing at the end of the item.
          const end = element.value.indexOf("\n", box);
          const caret = end < 0 ? element.value.length : end;
          element.setSelectionRange(caret, caret);
        }}
        onKeyDown={(event) => {
          const { altKey, ctrlKey, currentTarget: element, key, metaKey, shiftKey } = event;
          if (altKey || ctrlKey || metaKey || shiftKey || event.nativeEvent.isComposing) return;
          const edit = editFor(key, element.value, element.selectionStart, element.selectionEnd);
          if (!edit) return;
          event.preventDefault();
          type(element, edit);
        }}
        onMouseMove={({ clientX, clientY, currentTarget: element }) => {
          const over = boxAt(element, clientX, clientY) !== null;
          element.style.cursor = over ? "pointer" : "";
        }}
        ref={editor}
        value={text}
      />

      <footer aria-live="polite">
        {asking !== null ? (
          <p>{asking}, or Esc to cancel.</p>
        ) : error ? (
          <p className="error">{error}</p>
        ) : adjusting ? (
          <label>
            Transparency
            <input
              autoFocus
              max={MOST_TRANSPARENT}
              min={0}
              onChange={(event) => {
                const chosen = Number(event.target.value);
                setTransparency(chosen);
                void attempt(() => invoke("set_transparency", { transparency: chosen }));
              }}
              step={5}
              type="range"
              value={transparency}
            />
            {transparency}%
          </label>
        ) : deletedId !== null && !text ? (
          <button onClick={() => void undoDelete(deletedId)} type="button">
            <span>Note deleted. Undo</span>
            <kbd>Ctrl+Z</kbd>
          </button>
        ) : (
          <>
            {reminders.map(({ id, text }) => (
              <p className="reminder" key={id}>
                {text}
                <button
                  aria-label="Cancel reminder"
                  onClick={() => void cancelReminder(id)}
                  tabIndex={-1}
                  title="Cancel reminder"
                  type="button"
                >
                  <svg aria-hidden="true" height="8" viewBox="0 0 10 10" width="8">
                    <path d="M1 1l8 8M9 1L1 9" stroke="currentColor" strokeLinecap="round" />
                  </svg>
                </button>
              </p>
            ))}
            {hint ? (
              <p>{hint}</p>
            ) : (
              matches.map((note, index) => (
                <button
                  key={note.id}
                  onClick={() => void switchTo(() => invoke("read_note", { id: note.id }))}
                  type="button"
                >
                  <span>{firstLine(note.content)}</span>
                  <kbd>Ctrl+{index + 1}</kbd>
                </button>
              ))
            )}
          </>
        )}
      </footer>
    </main>
  );
}
