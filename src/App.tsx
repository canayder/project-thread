import { invoke } from "@tauri-apps/api/core";
import { flushSync } from "react-dom";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { boxAt } from "./boxes";
import Canvas, { type Target } from "./Canvas";
import { editFor, hintFor, type Edit } from "./lists";
import type { CanvasData } from "./scene";
import { shortcutFrom } from "./shortcut";
import Transparency from "./Transparency";
import { fit, useVoice } from "./voice";
import VoiceLine from "./VoiceLine";
import { words } from "./words";

type Note = { id: number; content: string };

/** What the app was left like, and what it was started for. */
type Start = {
  note: number | null;
  pinned: boolean;
  taken: string | null;
  transparency: number;
  /** Someone is new, and has not found the canvas yet. */
  welcome: boolean;
};

type Reminder = { id: number; text: string };

/** The note being written. It has no id until its first save. */
type Page = { id: number | null; text: string; saved: string };

const SAVE_DELAY = 300;
const MATCH_DELAY = 80;
/** How long the canvas says that something worked. */
const SAID_TIME = 3000;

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
  const [welcome, setWelcome] = useState(false);
  const [deletedId, setDeletedId] = useState<number | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [canvas, setCanvas] = useState<CanvasData | null>(null);
  /** What just worked, on the canvas. */
  const [said, setSaid] = useState<string | null>(null);
  const openingCanvas = useRef(false);
  const onCanvas = useRef(false);
  /** Notes deleted on the canvas. Words that were still on their way must not bring one back. */
  const gone = useRef(new Set<number>());
  onCanvas.current = canvas !== null;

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

  /** Writes what someone said where the caret is, or at the end of a page that has been left. */
  const write = useCallback(
    (said: Page, spoken: string) => {
      if (said.id !== null && gone.current.has(said.id)) return;
      const { current } = page;
      const here = said === current || (said.id !== null && said.id === current.id);
      const element = editor.current;
      if (here && element && !onCanvas.current) {
        const { selectionStart: from, selectionEnd: to, value } = element;
        const { insert, caret } = fit(value.slice(0, from), spoken, value.slice(to));
        if (!insert) return;
        type(element, { from, to, insert });
        if (caret < insert.length) element.setSelectionRange(from + caret, from + caret);
        // Typing scrolls along by itself, but this doesn't.
        if (to === value.length) element.scrollTop = element.scrollHeight;
        return;
      }
      const target = here ? current : said;
      target.text += fit(target.text, spoken, "").insert;
      if (here) setText(target.text);
      void attempt(() => save(target));
    },
    [attempt, save],
  );
  const voice = useVoice(
    useCallback(() => page.current, []),
    write,
  );
  const { discard, leave, press, release, settle } = voice;

  const open = useCallback((next: Page) => {
    if (next !== page.current) leave();
    // Catches anything typed while the last save was finishing.
    void attempt(() => save(page.current));
    page.current = next;
    // Drawn and focused at once, or a letter typed straight after a shortcut would be lost.
    flushSync(() => {
      setText(next.text);
      setMatches([]);
      setReminders([]);
      setHint(null);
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
  }, [attempt, leave, save, showReminders]);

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
    leave();
    await attempt(async () => {
      const from = page.current;
      await save(from);
      const notes = await invoke<CanvasData>("canvas");
      // The page may have been put away or switched in the meantime.
      if (page.current !== from) return;
      setCanvas(notes);
      setWelcome(false);
    });
    openingCanvas.current = false;
  }, [attempt, leave, save]);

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

  /** Changes the canvas by hand. It answers with how all notes are placed now. */
  const change = useCallback(
    (command: string, details: Record<string, unknown>) =>
      attempt(async () => {
        const notes = await invoke<CanvasData>(command, details);
        flushSync(() => setCanvas((shown) => shown && notes));
      }),
    [attempt],
  );

  const moveNotes = useCallback(
    (ids: number[], target: Target, x: number, y: number) =>
      change("move_notes", { ids, target, x, y }),
    [change],
  );

  const moveGroup = useCallback(
    (id: number | null, x: number, y: number) => change("move_group", { id, x, y }),
    [change],
  );

  const markNotes = useCallback(
    (ids: number[], done: boolean) => void change("mark_notes", { ids, done }),
    [change],
  );

  /** Deletes notes from the canvas for good, one way or another. */
  const lose = useCallback(
    (ids: number[], command: string, details: Record<string, unknown>) =>
      void attempt(async () => {
        const notes = await invoke<CanvasData>(command, details);
        ids.forEach((id) => gone.current.add(id));
        const { id } = page.current;
        flushSync(() => {
          if (id !== null && ids.includes(id)) {
            // The page behind the canvas showed one of them.
            page.current = blankPage();
            setText("");
            setReminders([]);
          }
          setMatches((shown) => shown.filter((note) => !ids.includes(note.id)));
          setCanvas((shown) => shown && notes);
        });
      }),
    [attempt],
  );

  const deleteNotes = useCallback(
    (ids: number[]) => lose(ids, "delete_notes", { ids }),
    [lose],
  );

  const deleteGroup = useCallback(
    (id: number, notes: number[]) => lose(notes, "delete_group", { id, notes }),
    [lose],
  );

  const removeExamples = useCallback(
    () => lose(canvas?.examples ?? [], "remove_examples", {}),
    [canvas, lose],
  );

  const listGroup = useCallback(
    (id: number, listed: boolean) => void change("list_group", { id, listed }),
    [change],
  );

  const copyGroup = useCallback(
    (id: number) =>
      void attempt(async () => {
        await navigator.clipboard.writeText(await invoke<string>("group_text", { id }));
        setSaid("All notes copied");
      }),
    [attempt],
  );

  const exportGroup = useCallback(
    (id: number) =>
      void attempt(async () => {
        const file = await invoke<string | null>("export_group", { id });
        if (file !== null) setSaid(`Saved as ${file}`);
      }),
    [attempt],
  );

  useEffect(() => {
    if (said === null) return;
    const timer = window.setTimeout(() => setSaid(null), SAID_TIME);
    return () => window.clearTimeout(timer);
  }, [said]);

  const renameGroup = useCallback(
    (id: number, title: string) => void change("rename_group", { id, title }),
    [change],
  );

  const addGroup = useCallback(
    (title: string, x: number, y: number) => void change("add_group", { title, x, y }),
    [change],
  );

  const deleteNote = useCallback(
    () =>
      attempt(async () => {
        await save(page.current);
        const target = page.current;
        const { id } = target;
        if (id === null || !target.text.trim()) return;
        // Words still on their way would bring the note back.
        discard();
        await invoke("delete_note", { id });
        // Nothing left to save, or leaving the page would bring the note back.
        target.saved = target.text;
        open(blankPage());
        setDeletedId(id);
      }),
    [attempt, discard, open, save],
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
          await settle();
          await save(page.current);
          await invoke("quit");
        }),
      ),
    ];
    return () => listeners.forEach((listener) => void listener.then((stop) => stop()));
  }, [attempt, newNote, openNote, putAway, save, settle, showReminders]);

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
    void invoke<Start>("page_ready", { language: navigator.language }).then(
      ({ note, pinned, taken, transparency, welcome }) => {
        setPinned(pinned);
        setWelcome(welcome);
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
    const onBlur = () => {
      // Letting go of the keys goes unseen from here on.
      release();
      void attempt(() => save(page.current));
    };
    const onKeyUp = ({ key }: KeyboardEvent) => {
      if (key === "Control" || key.toLowerCase() === "m") release();
    };
    window.addEventListener("focus", focusEditor);
    window.addEventListener("blur", onBlur);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("wheel", onWheel);
      window.removeEventListener("focus", focusEditor);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("keyup", onKeyUp);
    };
  }, [attempt, canvas, release, save, zoomOut]);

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
      if (key === "m") return handle(() => event.repeat || press());
      if (key === "z" && deletedId !== null && !text) {
        return handle(() => undoDelete(deletedId));
      }
    }

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [asking, canvas, deleteNote, deletedId, matches, newNote, open, pin, press, putAway, switchTo, text, undoDelete, zoomOut]);

  return (
    <main
      className="page"
      style={{ "--solid": `${100 - transparency}%` } as CSSProperties}
    >
      {canvas && (
        <Canvas
          current={page.current.id}
          data={canvas}
          onAdd={addGroup}
          onCopyGroup={copyGroup}
          onDelete={deleteNotes}
          onDeleteGroup={deleteGroup}
          onExportGroup={exportGroup}
          onList={listGroup}
          onMark={markNotes}
          onMove={moveNotes}
          onMoveGroup={moveGroup}
          onOpen={openFromCanvas}
          onRemoveExamples={removeExamples}
          onRename={renameGroup}
          said={said}
        />
      )}

      <div className="handle" data-tauri-drag-region>
        <button
          className={welcome ? "all welcome" : "all"}
          onClick={() => (canvas ? open(page.current) : void zoomOut())}
          tabIndex={-1}
          title={canvas ? `${words.back} (Esc)` : `${words.allNotes} (Ctrl+-)`}
          type="button"
        >
          {canvas ? (
            <svg aria-hidden="true" height="12" viewBox="0 0 12 12" width="12">
              <path
                d="M7.5 2L3.5 6l4 4"
                fill="none"
                stroke="currentColor"
                strokeLinecap="round"
                strokeLinejoin="round"
                strokeWidth="1.5"
              />
            </svg>
          ) : (
            <svg aria-hidden="true" fill="currentColor" height="12" viewBox="0 0 12 12" width="12">
              <rect height="4.5" rx="1" width="4.5" x="0.5" y="0.5" />
              <rect height="4.5" rx="1" width="4.5" x="7" y="0.5" />
              <rect height="4.5" rx="1" width="4.5" x="0.5" y="7" />
              <rect height="4.5" rx="1" width="4.5" x="7" y="7" />
            </svg>
          )}
          {canvas ? words.back : words.allNotes}
        </button>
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
          <Transparency
            onChange={setTransparency}
            onDone={() => void attempt(() => invoke("set_transparency", { transparency }))}
            value={transparency}
          />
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
        {!canvas && (
          <button
            aria-label="Talk"
            aria-pressed={["starting", "listening"].includes(voice.state.is)}
            className="talk"
            onLostPointerCapture={release}
            // Keeps the caret in the note.
            onMouseDown={(event) => event.preventDefault()}
            onPointerDown={(event) => {
              if (event.button !== 0) return;
              event.currentTarget.setPointerCapture(event.pointerId);
              press();
            }}
            tabIndex={-1}
            title="Talk (hold, or Ctrl+M)"
            type="button"
          >
            <svg aria-hidden="true" height="14" viewBox="0 0 14 14" width="14">
              <rect fill="currentColor" height="7" rx="2" width="4" x="5" y="1" />
              <path
                d="M3 6.5a4 4 0 0 0 8 0M7 10.5v2.5"
                fill="none"
                stroke="currentColor"
                strokeLinecap="round"
              />
            </svg>
          </button>
        )}
      </div>

      <textarea
        aria-hidden={canvas !== null}
        aria-label="Note"
        autoFocus
        onChange={(event) => {
          page.current.text = event.target.value;
          setText(event.target.value);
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
        placeholder={welcome ? words.welcome : undefined}
        ref={editor}
        // Behind the canvas, Tab must not get here, where typing would go unseen.
        tabIndex={canvas ? -1 : undefined}
        value={text}
      />

      <footer aria-live="polite">
        {asking !== null ? (
          <p>{asking}, or Esc to cancel.</p>
        ) : error ? (
          <p className="error">{error}</p>
        ) : deletedId !== null && !text ? (
          <button onClick={() => void undoDelete(deletedId)} type="button">
            <span>Note deleted. Undo</span>
            <kbd>Ctrl+Z</kbd>
          </button>
        ) : (
          <>
            <VoiceLine onFetch={press} state={voice.state} />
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
