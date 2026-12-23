/** Turns a key press into a shortcut such as "Ctrl+Shift+Space", or null if it can't be one. */
export function shortcutFrom(event: KeyboardEvent): string | null {
  const key = event.code.replace(/^(Key|Digit)/, "");
  const usable = /^([A-Z]|[0-9]|F[0-9]{1,2}|Space|Backquote)$/.test(key);
  // Shift alone would take an ordinary character away from every other app.
  if (!usable || !(event.ctrlKey || event.altKey || event.metaKey)) return null;

  return [
    event.ctrlKey && "Ctrl",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
    event.metaKey && "Super",
    key,
  ]
    .filter(Boolean)
    .join("+");
}
