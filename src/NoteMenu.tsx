import { useState } from "react";
import { Confirm, Menu } from "./Menu";
import type { Card } from "./scene";

type Props = {
  cards: Card[];
  x: number;
  y: number;
  onClose: () => void;
  onMark: (done: boolean) => void;
  onDelete: () => void;
};

/** What can be done with notes on the canvas. Deleting asks once more. */
export default function NoteMenu({ cards, onClose, onDelete, onMark, x, y }: Props) {
  const [deleting, setDeleting] = useState(false);
  const several = cards.length > 1;
  const done = cards.every((card) => card.done);

  if (deleting) {
    return (
      <Confirm
        action="Delete"
        onCancel={onClose}
        onConfirm={onDelete}
        title={several ? `Delete ${cards.length} notes?` : "Delete this note?"}
      >
        {!several && <p className="text">{cards[0].text}</p>}
        <p>This can’t be undone.</p>
      </Confirm>
    );
  }

  const which = several ? `${cards.length} notes ` : "";
  return (
    <Menu
      choices={[
        { name: `Mark ${which}as ${done ? "not done" : "done"}`, act: () => onMark(!done) },
        { name: `Delete ${which.trim() || "note"}…`, act: () => setDeleting(true) },
      ]}
      onClose={onClose}
      x={x}
      y={y}
    />
  );
}
