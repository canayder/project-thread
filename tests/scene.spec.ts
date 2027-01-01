import { expect, test } from "@playwright/test";
import { buildScene, CARD, GAP, ROW, type Box, type Card } from "../src/scene";

/** Always the same numbers, so that a failure can be repeated. */
function numbers(seed: number) {
  return () => {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    return seed / 2147483648;
  };
}

/** Groups of any shape, a cell apart from each other, as the app places them. */
function canvas(seed: number): Card[] {
  const random = numbers(seed);
  const cells = new Map<string, number>();
  const cards: Card[] = [];
  const free = (group: number, column: number, row: number) => {
    for (const x of [-1, 0, 1]) {
      for (const y of [-1, 0, 1]) {
        const other = cells.get(`${column + x} ${row + y}`);
        if (other !== undefined && (other !== group || (x === 0 && y === 0))) return false;
      }
    }
    return true;
  };
  for (let group = 1; group <= 10; group += 1) {
    let [column, row] = [Math.floor(random() * 16) - 8, Math.floor(random() * 12) - 6];
    const size = 1 + Math.floor(random() * 30);
    for (let tries = 0, placed = 0; tries < 400 && placed < size; tries += 1) {
      if (free(group, column, row)) {
        cells.set(`${column} ${row}`, group);
        cards.push({ id: cards.length + 1, text: "", group, x: column * 264, y: row * 184, done: false });
        placed += 1;
      }
      // Winding shapes are the hard ones, because other groups can be inside their bends.
      if (random() < 0.5) column += random() < 0.5 ? 1 : -1;
      else row += random() < 0.5 ? 1 : -1;
    }
  }
  return cards;
}

const touch = (a: Box, b: Box) =>
  a.left - GAP < b.right + GAP &&
  a.right + GAP > b.left - GAP &&
  a.top - GAP < b.bottom + GAP &&
  a.bottom + GAP > b.top - GAP;

test("lists never cover another group, whatever shape the groups have", () => {
  let lists = 0;
  let blocked = 0;
  for (let seed = 1; seed <= 200; seed += 1) {
    const cards = canvas(seed);
    const groups = new Set(cards.map((card) => card.group!));
    const listed = [...groups].filter((group) => group % 2 === seed % 2);
    const scene = buildScene({ cards, titles: {}, empty: [], examples: [], listed });
    for (const list of scene.groups.filter((group) => group.listed)) {
      lists += 1;
      const covers = scene.groups.some(
        (other) =>
          other !== list &&
          (other.listed
            ? touch(list, other)
            : other.cards.some(({ x, y }) =>
                touch(list, {
                  left: x - CARD.width / 2,
                  right: x + CARD.width / 2,
                  top: y - CARD.height / 2,
                  bottom: y + CARD.height / 2,
                }),
              )),
      );
      if (covers) blocked += 1;
    }
  }
  console.log(`${blocked} of ${lists} lists cover another group`);
  expect(lists).toBeGreaterThan(500);
  expect(blocked).toBe(0);
});

test("a list keeps every note once, inside its sheet", () => {
  for (const count of [1, 2, 9, 40, 300]) {
    const side = Math.ceil(Math.sqrt(count));
    const cards = Array.from({ length: count }, (_, index): Card => ({
      id: index + 1, text: "", group: 1, x: 264 * (index % side), y: 184 * Math.floor(index / side), done: false,
    }));
    const [list] = buildScene({ cards, titles: {}, empty: [], examples: [], listed: [1] }).groups;
    const spots = new Set(list.cards.map(({ x, y }) => `${x} ${y}`));
    expect(spots.size).toBe(count);
    for (const { height, width, x, y } of list.cards) {
      expect([width, height]).toEqual([ROW.width, ROW.height]);
      expect(x - width / 2).toBeGreaterThanOrEqual(list.left);
      expect(x + width / 2).toBeLessThanOrEqual(list.right);
      expect(y - height / 2).toBeGreaterThanOrEqual(list.top);
      expect(y + height / 2).toBeLessThanOrEqual(list.bottom);
    }
    // It is under the same title as the cards were.
    expect((list.left + list.right) / 2).toBe((264 * (Math.min(side, count) - 1)) / 2);
    expect(list.top).toBe(-CARD.height / 2);
  }
});

test("ten thousand notes in lists are laid out at once", () => {
  const cards = Array.from({ length: 10_000 }, (_, index): Card => {
    const group = Math.floor(index / 20);
    return {
      id: index + 1, text: "", group: group + 1, done: false,
      x: 264 * ((group % 25) * 7 + (index % 5)), y: 184 * (Math.floor(group / 25) * 6 + Math.floor((index % 20) / 5)),
    };
  });
  const listed = Array.from({ length: 500 }, (_, index) => index + 1);
  const start = performance.now();
  buildScene({ cards, titles: {}, empty: [], examples: [], listed });
  const took = performance.now() - start;
  console.log(`${took.toFixed(0)} ms`);
  expect(took).toBeLessThan(250);
});
