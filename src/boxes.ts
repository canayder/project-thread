import { boxes } from "./lists";

type Places = { at: number; left: number; right: number; top: number; bottom: number }[];

let measured: { text: string; width: number; places: Places } | null = null;

/** Where each checkbox is drawn. A text area doesn't say, so an unseen copy of it is measured. */
function measure(element: HTMLTextAreaElement): Places {
  const text = element.value;
  // Leaves out the scrollbar, which makes the lines shorter.
  const width = element.clientWidth;
  if (measured?.text === text && measured.width === width) return measured.places;

  const found = boxes(text);
  const places: Places = [];
  if (found.length > 0) {
    const copy = document.createElement("div");
    const style = getComputedStyle(element);
    copy.style.cssText = `position:absolute;visibility:hidden;top:0;left:0;box-sizing:border-box;
      white-space:pre-wrap;overflow-wrap:break-word;width:${width}px;`;
    copy.style.font = style.font;
    copy.style.padding = style.padding;
    const drawn = document.createTextNode(text);
    copy.append(drawn);
    document.body.append(copy);
    const range = document.createRange();
    for (const at of found) {
      range.setStart(drawn, at);
      range.setEnd(drawn, at + 1);
      const { bottom, left, right, top } = range.getBoundingClientRect();
      places.push({ at, bottom, left, right, top });
    }
    copy.remove();
  }
  measured = { text, width, places };
  return places;
}

/** The place in the text of the checkbox under the pointer. */
export function boxAt(element: HTMLTextAreaElement, x: number, y: number): number | null {
  const frame = element.getBoundingClientRect();
  const across = x - frame.left;
  const down = y - frame.top + element.scrollTop;
  const found = measure(element).find(
    ({ bottom, left, right, top }) =>
      across >= left - 4 && across <= right + 2 && down >= top - 2 && down <= bottom + 2,
  );
  return found?.at ?? null;
}
