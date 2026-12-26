/** Checkboxes and lists are ordinary characters in the text, so a note stays plain text. */

/** Puts `insert` in place of the text between `from` and `to`. */
export type Edit = { from: number; to: number; insert: string };

const BOX = "☐ ";
const BULLET = "• ";
const ITEM = /^(\s*)([☐☑•*-]|\d{1,3}[.)])( +)/;
const COMMANDS: [string, string][] = [
  ["/checkbox", BOX],
  ["/check", BOX],
  ["/todo", BOX],
  ["/yapılacak", BOX],
  ["[]", BOX],
  ["[ ]", BOX],
  ["/list", BULLET],
  ["/liste", BULLET],
];

const lineStart = (text: string, at: number) => text.lastIndexOf("\n", at - 1) + 1;

function lineEnd(text: string, at: number) {
  const end = text.indexOf("\n", at);
  return end < 0 ? text.length : end;
}

/** What the start of the line up to the caret turns into when Space or Enter follows it. */
function command(text: string, caret: number, key: string): Edit | null {
  const start = lineStart(text, caret);
  const typed = text.slice(start, caret);
  const word = typed.trimStart();
  const from = caret - word.length;
  if (key === " " && (word === "-" || word === "*")) return { from, to: caret, insert: BULLET };
  const found = COMMANDS.find(([name]) => name === word.toLowerCase());
  if (!found) return null;
  // Text that already follows on the line becomes the item.
  const to = text[caret] === " " ? caret + 1 : caret;
  return { from, to, insert: found[1] };
}

/** What a key does in a list, or null when it does what it always does. */
export function editFor(key: string, text: string, from: number, to: number): Edit | null {
  if (from !== to) return null;
  if (key === " " || key === "Enter") {
    const edit = command(text, from, key);
    if (edit) return edit;
  }
  if (key !== "Enter" && key !== "Backspace") return null;

  const start = lineStart(text, from);
  const item = ITEM.exec(text.slice(start, lineEnd(text, from)));
  if (!item) return null;
  const [marker, indent, sign, space] = item;
  const content = start + marker.length;
  if (key === "Backspace") {
    // One press takes away a box or bullet with its space.
    const drawn = "☐☑•".includes(sign);
    return drawn && from === content ? { from: start + indent.length, to: from, insert: "" } : null;
  }
  if (from < content) return null;
  if (!text.slice(content, lineEnd(text, from)).trim()) {
    // Enter on an empty item ends the list.
    return { from: start, to: lineEnd(text, from), insert: "" };
  }
  const next = /\d/.test(sign) ? `${parseInt(sign) + 1}${sign.slice(-1)}` : sign === "☑" ? "☐" : sign;
  return { from, to: from, insert: `\n${indent}${next}${space}` };
}

/** Gives every selected line a checkbox, or takes the boxes away when all of them have one. */
export function toggleBoxes(text: string, from: number, to: number): Edit {
  const start = lineStart(text, from);
  const end = lineEnd(text, to);
  const lines = text.slice(start, end).split("\n");
  const filled = lines.filter((line) => line.trim());
  const all = filled.length > 0 && filled.every((line) => /^\s*[☐☑] /.test(line));
  const insert = lines
    .map((line) => {
      if (all) return line.replace(/^(\s*)[☐☑] /, "$1");
      if (/^\s*[☐☑] /.test(line) || (!line.trim() && lines.length > 1)) return line;
      const bare = line.replace(ITEM, "$1");
      const indent = /^\s*/.exec(bare)![0];
      return indent + BOX + bare.slice(indent.length);
    })
    .join("\n");
  return { from: start, to: end, insert };
}

/** Where the checkboxes are in the text. */
export function boxes(text: string): number[] {
  return [...text.matchAll(/^[^\S\n]*([☐☑]) /gm)].map(
    (found) => found.index + found[0].length - 2,
  );
}

/** Says what a command does once it is being typed. */
export function hintFor(text: string, caret: number): string | null {
  const word = text.slice(lineStart(text, caret), caret).trimStart().toLowerCase();
  if (!/^\/\S*$/.test(word)) return null;
  const found = COMMANDS.find(([name]) => name.startsWith(word));
  if (!found) return null;
  if (word === "/") return "/checkbox makes a checkbox, /list makes a list";
  return `Press Space for a ${found[1] === BOX ? "checkbox" : "list"}`;
}
