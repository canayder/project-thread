import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";

type Note = {
  id: number;
  content: string;
  created_at: string;
  modified_at: string;
};

function formatDate(value: string) {
  return new Intl.DateTimeFormat(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(new Date(value));
}

function preview(content: string) {
  return content.replace(/\s+/g, " ").trim();
}

export default function App() {
  const [notes, setNotes] = useState<Note[]>([]);
  const [draft, setDraft] = useState("");
  const [editingId, setEditingId] = useState<number | null>(null);
  const [search, setSearch] = useState("");
  const [relatedNotes, setRelatedNotes] = useState<Note[]>([]);
  const [error, setError] = useState("");
  const editorRef = useRef<HTMLTextAreaElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const suggestedNotes = relatedNotes.filter((note) => note.id !== editingId);

  const refreshNotes = useCallback(async (query: string) => {
    const nextNotes = await invoke<Note[]>("list_notes", { query });
    setNotes(nextNotes);
  }, []);

  useEffect(() => {
    const value = draft.trim();
    if (!value) {
      setRelatedNotes([]);
      return;
    }

    let active = true;
    const timeout = window.setTimeout(() => {
      void invoke<Note[]>("related_notes", { content: value })
        .then((matches) => {
          if (active) setRelatedNotes(matches);
        })
        .catch((reason: unknown) => {
          if (active) setError(String(reason));
        });
    }, 180);

    return () => {
      active = false;
      window.clearTimeout(timeout);
    };
  }, [draft]);

  useEffect(() => {
    const timeout = window.setTimeout(() => {
      void refreshNotes(search).catch((reason: unknown) => {
        setError(String(reason));
      });
    }, search.trim() ? 120 : 0);

    return () => window.clearTimeout(timeout);
  }, [refreshNotes, search]);

  useEffect(() => {
    function focusSearch(event: KeyboardEvent) {
      const target = event.target;
      const isEditingText =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        (target instanceof HTMLElement && target.isContentEditable);

      if (event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey && !isEditingText) {
        event.preventDefault();
        searchRef.current?.focus();
      }
    }

    window.addEventListener("keydown", focusSearch);
    return () => window.removeEventListener("keydown", focusSearch);
  }, []);

  async function saveNote() {
    const content = draft.trim();
    if (!content) return;

    try {
      if (editingId === null) {
        await invoke<Note>("create_note", { content });
      } else {
        await invoke<Note>("update_note", { id: editingId, content });
      }

      setDraft("");
      setEditingId(null);
      setRelatedNotes([]);
      setError("");
      await refreshNotes(search);
      editorRef.current?.focus();
    } catch (reason) {
      setError(String(reason));
    }
  }

  function startEditing(note: Note) {
    setEditingId(note.id);
    setDraft(note.content);
    setError("");
    editorRef.current?.focus();
  }

  function cancelEditing() {
    setEditingId(null);
    setDraft("");
    setRelatedNotes([]);
    editorRef.current?.focus();
  }

  return (
    <main className="app-shell">
      <header className="topbar">
        <div className="brand">
          <span className="brand-mark" aria-hidden="true">
            <span />
            <span />
            <span />
          </span>
          <span>thread</span>
        </div>
        <div className="local-status">
          <span className="status-dot" />
          Saved on this device
        </div>
      </header>

      <div className="workspace">
        <section className="capture-panel" aria-label="Note editor">
          <div className="capture-heading">
            <p className="eyebrow">{editingId === null ? "QUICK CAPTURE" : "EDIT NOTE"}</p>
            <h1>{editingId === null ? "Get it out of your head." : "Pick up the thread."}</h1>
            <p className="subheading">
              A quiet place for the thoughts you want to find again.
            </p>
          </div>

          <div className="editor-card">
            <textarea
              ref={editorRef}
              autoFocus
              value={draft}
              onChange={(event) => setDraft(event.target.value)}
              onKeyDown={(event) => {
                if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
                  event.preventDefault();
                  void saveNote();
                }
                if (event.key === "Escape" && editingId !== null) cancelEditing();
              }}
              placeholder="What's on your mind?"
              aria-label="Write a note"
            />
            <div className="editor-footer">
              <span className="shortcut">
                {editingId !== null && (
                  <button className="text-button" onClick={cancelEditing} type="button">
                    Cancel
                  </button>
                )}
                <kbd>Ctrl</kbd> <span>+</span> <kbd>Enter</kbd> <span>to save</span>
              </span>
              <button
                className="save-button"
                disabled={!draft.trim()}
                onClick={() => void saveNote()}
                type="button"
              >
                {editingId === null ? "Save note" : "Save changes"}
                <span aria-hidden="true">↗</span>
              </button>
            </div>
          </div>

          {error && <p className="error-message" role="alert">{error}</p>}

          {suggestedNotes.length > 0 && (
            <div className="related-section">
              <p className="eyebrow">YOU'VE THOUGHT ABOUT THIS</p>
              <div className="related-list">
                {suggestedNotes.map((note) => (
                  <button
                    className="related-note"
                    key={note.id}
                    onClick={() => startEditing(note)}
                    type="button"
                  >
                    <span className="related-icon" aria-hidden="true">↗</span>
                    <span>{preview(note.content)}</span>
                  </button>
                  ))}
              </div>
            </div>
          )}

          <p className="privacy-note">
            Your notes stay here. No account, no sync, no noise.
          </p>
        </section>

        <aside className="notes-panel" aria-label="Your notes">
          <div className="notes-heading">
            <div>
              <p className="eyebrow">YOUR SPACE</p>
              <h2>
                All notes <span>{notes.length}</span>
              </h2>
            </div>
          </div>

          <label className="search-box">
            <span className="search-icon" aria-hidden="true">⌕</span>
            <input
              ref={searchRef}
              type="search"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder="Find a note"
              aria-label="Search notes"
            />
            <kbd> / </kbd>
          </label>

          <div className="notes-list" aria-live="polite">
            {notes.length === 0 ? (
              <div className="empty-state">
                <span className="empty-mark" aria-hidden="true">· · ·</span>
                <p>{search ? "No notes match that search." : "Your first note is waiting."}</p>
              </div>
            ) : (
              notes.map((note) => (
                <button
                  className={`note-card${editingId === note.id ? " selected" : ""}`}
                  key={note.id}
                  onClick={() => startEditing(note)}
                  type="button"
                >
                  <span className="note-preview">{preview(note.content)}</span>
                  <span className="note-date">
                    {editingId === note.id
                      ? "Editing"
                      : note.modified_at === note.created_at
                        ? `Created ${formatDate(note.created_at)}`
                        : `Updated ${formatDate(note.modified_at)} · Created ${formatDate(note.created_at)}`}
                  </span>
                </button>
              ))
            )}
          </div>
          <p className="notes-footer">A small collection, all yours.</p>
        </aside>
      </div>
    </main>
  );
}
