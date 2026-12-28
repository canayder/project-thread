import { useRef, useState } from "react";

type Props = {
  /** In percent. */
  value: number;
  onChange: (value: number) => void;
  /** The icon was let go, so the value is final. */
  onDone: () => void;
};

/** Any more and the text gets hard to read. */
const MOST = 70;
/** Short enough to fit between the icon and the edge of the window. */
const TRACK = 96;

/** An icon that turns into a slider while it is held. The handle starts under the pointer. */
export default function Transparency({ value, onChange, onDone }: Props) {
  const press = useRef({ x: 0, from: 0 });
  /** Where the handle was on the track when the press began. */
  const [held, setHeld] = useState<number | null>(null);
  const handle = (value / MOST) * TRACK;

  const letGo = () => {
    if (held === null) return;
    setHeld(null);
    onDone();
  };

  return (
    <button
      aria-label="Transparency"
      aria-pressed={held !== null}
      className="clear"
      onLostPointerCapture={letGo}
      // Keeps the caret in the note.
      onMouseDown={(event) => event.preventDefault()}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        press.current = { x: event.clientX, from: handle };
        setHeld(handle);
      }}
      onPointerMove={(event) => {
        if (held === null) return;
        const at = press.current.from + event.clientX - press.current.x;
        const share = Math.min(1, Math.max(0, at / TRACK));
        const chosen = Math.round(share * MOST);
        if (chosen !== value) onChange(chosen);
      }}
      tabIndex={-1}
      title={held === null ? "Transparency (hold and drag)" : undefined}
      type="button"
    >
      <svg aria-hidden="true" height="12" viewBox="0 0 12 12" width="12">
        <circle cx="6" cy="6" fill="none" r="5" stroke="currentColor" />
        <path d="M6 1a5 5 0 0 1 0 10z" fill="currentColor" />
      </svg>
      {held !== null && (
        <span className="slider" style={{ marginLeft: -held }}>
          <span className="track" style={{ width: TRACK }}>
            <span style={{ left: handle }} />
          </span>
          {value}%
        </span>
      )}
    </button>
  );
}
