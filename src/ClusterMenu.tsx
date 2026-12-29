import { useState } from "react";
import { Confirm, Menu, type Choice } from "./Menu";
import type { Group } from "./scene";

type Props = {
  group: Group;
  x: number;
  y: number;
  onClose: () => void;
  onList: (listed: boolean) => void;
  onCopy: () => void;
  onExport: () => void;
  onDelete: () => void;
};

/** What can be done with a whole cluster. Deleting takes its notes along, so it warns first. */
export default function ClusterMenu({
  group: { cards, listed, title },
  onClose,
  onCopy,
  onDelete,
  onExport,
  onList,
  x,
  y,
}: Props) {
  const [deleting, setDeleting] = useState(false);
  const count = cards.length;

  if (deleting) {
    const notes = count === 1 ? "the note" : `all ${count} notes`;
    return (
      <Confirm
        action={count ? "Delete everything" : "Delete"}
        onCancel={onClose}
        onConfirm={onDelete}
        title="Delete this cluster?"
      >
        <p className="text">{title}</p>
        <p className="warning">
          {count
            ? `The cluster and ${notes} inside it will be lost forever.`
            : "The cluster will be lost forever. It has no notes inside it."}
        </p>
      </Confirm>
    );
  }

  const choices: Choice[] = [
    { name: "Delete cluster…", act: () => setDeleting(true), danger: true },
  ];
  if (count) {
    choices.unshift(
      { name: listed ? "Show as cards" : "Show as list", act: () => onList(!listed) },
      { name: "Copy all notes", act: onCopy },
      { name: "Export…", act: onExport },
    );
  }
  return <Menu choices={choices} onClose={onClose} x={x} y={y} />;
}
