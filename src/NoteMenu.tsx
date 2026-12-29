import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import type { Card } from "./scene";

/** The notes that were right-clicked, and where in the window. */
export type Asked = { cards: Card[]; x: number; y: number };

type Props = {
  asked: Asked;
  onClose: () => void;
  onMark: (done: boolean) => void;
  onDelete: () => void;
};

/** What can be done with notes on the canvas. Deleting asks once more. */
export default function NoteMenu({ asked: { cards, x, y }, onClose, onDelete, onMark }: Props) {
  const [deleting, setDeleting] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const several = cards.length > 1;
  const done = cards.every((card) => card.done);

  useEffect(() => {
    if (deleting) dialog.current?.showModal();
  }, [deleting]);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    // Keys are for the menu, not for the canvas, which has already seen to Esc.
    event.stopPropagation();
    const steps: Record<string, number> = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };
    const step = steps[event.key];
    if (!step) return;
    event.preventDefault();
    const buttons = [...event.currentTarget.querySelectorAll("button")];
    const at = buttons.findIndex((button) => button === document.activeElement);
    buttons[(at + step + buttons.length) % buttons.length].focus();
  };

  if (deleting) {
    return (
      <dialog aria-labelledby="deleting" className="confirm" onKeyDown={onKeyDown} ref={dialog}>
        <h2 id="deleting">{several ? `Delete ${cards.length} notes?` : "Delete this note?"}</h2>
        {!several && <p className="text">{cards[0].text}</p>}
        <p>This can’t be undone.</p>
        <div>
          <button autoFocus onClick={onClose} type="button">
            Cancel
          </button>
          <button className="delete" onClick={onDelete} type="button">
            Delete
          </button>
        </div>
      </dialog>
    );
  }

  const which = several ? `${cards.length} notes ` : "";
  return (
    <div
      className="menu"
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) onClose();
      }}
      onContextMenu={(event) => event.preventDefault()}
      onKeyDown={onKeyDown}
      role="menu"
      style={{ left: `min(${x}px, 100% - 192px)`, top: `min(${y}px, 100% - 82px)` }}
    >
      <button autoFocus onClick={() => onMark(!done)} role="menuitem" type="button">
        Mark {which}as {done ? "not done" : "done"}
      </button>
      <button onClick={() => setDeleting(true)} role="menuitem" type="button">
        Delete {which.trim() || "note"}…
      </button>
    </div>
  );
}
