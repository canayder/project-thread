import { useEffect, useRef, type KeyboardEvent, type ReactNode } from "react";

/** Lets the arrow keys go through the buttons. */
function onKeyDown(event: KeyboardEvent<HTMLElement>) {
  // Keys are for the menu, not for the canvas, which has already seen to Esc.
  event.stopPropagation();
  const steps: Record<string, number> = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };
  const step = steps[event.key];
  if (!step) return;
  event.preventDefault();
  const buttons = [...event.currentTarget.querySelectorAll("button")];
  const at = buttons.findIndex((button) => button === document.activeElement);
  buttons[(at + step + buttons.length) % buttons.length].focus();
}

export type Choice = { name: string; act: () => void; danger?: boolean };

type MenuProps = { choices: Choice[]; x: number; y: number; onClose: () => void };

/** What a right-click offers, at a point in the window. */
export function Menu({ choices, onClose, x, y }: MenuProps) {
  // Each button is 33 high, and the frame around them takes 10.
  const height = 33 * choices.length + 10;
  return (
    <div
      className="menu"
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) onClose();
      }}
      onContextMenu={(event) => event.preventDefault()}
      onKeyDown={onKeyDown}
      role="menu"
      style={{ left: `min(${x}px, 100% - 192px)`, top: `min(${y}px, 100% - ${height + 8}px)` }}
    >
      {choices.map(({ act, danger, name }, index) => (
        <button
          autoFocus={index === 0}
          className={danger ? "danger" : undefined}
          key={name}
          onClick={act}
          role="menuitem"
          type="button"
        >
          {name}
        </button>
      ))}
    </div>
  );
}

type ConfirmProps = {
  title: string;
  /** What the button that goes ahead says. */
  action: string;
  children: ReactNode;
  onCancel: () => void;
  onConfirm: () => void;
};

/** Asks once more before something that can't be undone. */
export function Confirm({ action, children, onCancel, onConfirm, title }: ConfirmProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog aria-labelledby="asking" className="confirm" onKeyDown={onKeyDown} ref={dialog}>
      <h2 id="asking">{title}</h2>
      {children}
      <div>
        <button autoFocus onClick={onCancel} type="button">
          Cancel
        </button>
        <button className="delete" onClick={onConfirm} type="button">
          {action}
        </button>
      </div>
    </dialog>
  );
}
