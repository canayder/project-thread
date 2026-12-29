export type Card = {
  id: number;
  text: string;
  group: number | null;
  x: number;
  y: number;
  done: boolean;
};
/** `empty` holds the places of groups that have a title and no notes. */
export type CanvasData = {
  cards: Card[];
  titles: Record<string, string>;
  empty: { id: number; x: number; y: number }[];
};

/** The canvas point in the middle of the window, and how many pixels one canvas unit takes. */
export type Camera = { x: number; y: number; scale: number };

// Must match CARD and GAP in src-tauri/src/arrange.rs.
export const CARD = { width: 240, height: 160 };
export const GAP = 24;

export const MIN_SCALE = 0.02;
export const MAX_SCALE = 1.8;
/** Below this, notes are plain shapes and only group titles can be read. */
export const READABLE = 0.3;
/** How far a title is above its group, in window pixels. */
export const TITLE_RISE = 10;
/** Above this, cards show the note itself instead of its first line in large type. */
const FULL_TEXT = 0.62;

const FAMILY = '"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif';
const PADDING = 16;
/** How much of a note that is done still shows. */
const FADED = 0.5;
const FULL = { font: `15px ${FAMILY}`, line: 21, lines: 6 };
const LARGE = { font: `600 24px ${FAMILY}`, line: 30, lines: 4 };

type Theme = { paper: string; card: string; ink: string; quiet: string; edge: string; accent: string };
const LIGHT: Theme = {
  paper: "#f7f7f7",
  card: "#ffffff",
  ink: "#1f1f1f",
  quiet: "#6b6b6b",
  edge: "#dedede",
  accent: "#3b6fd4",
};
const DARK: Theme = {
  paper: "#141416",
  card: "#1c1c1e",
  ink: "#ececec",
  quiet: "#9b9b9b",
  edge: "#38383b",
  accent: "#7ea6f4",
};
const HUES = [145, 215, 35, 280, 185, 340, 60, 250];

type Placed = Card & { full?: string[]; large?: string[] };
export type Group = {
  id: number | null;
  title: string;
  cards: Placed[];
  left: number;
  top: number;
  right: number;
  bottom: number;
};

export type Scene = { cards: Placed[]; groups: Group[] };

const around = ({ x, y }: { x: number; y: number }) => ({
  left: x - CARD.width / 2,
  top: y - CARD.height / 2,
  right: x + CARD.width / 2,
  bottom: y + CARD.height / 2,
});

export function buildScene(data: CanvasData): Scene {
  const groups = new Map<number | null, Group>();
  for (const card of data.cards) {
    let group = groups.get(card.group);
    if (!group) {
      const title = card.group === null ? "Loose notes" : (data.titles[card.group] ?? "");
      group = {
        id: card.group,
        title,
        cards: [],
        left: Infinity,
        top: Infinity,
        right: -Infinity,
        bottom: -Infinity,
      };
      groups.set(card.group, group);
    }
    group.cards.push(card);
    const { left, top, right, bottom } = around(card);
    group.left = Math.min(group.left, left);
    group.right = Math.max(group.right, right);
    group.top = Math.min(group.top, top);
    group.bottom = Math.max(group.bottom, bottom);
  }
  for (const { id, x, y } of data.empty) {
    groups.set(id, { id, title: data.titles[id] ?? "", cards: [], ...around({ x, y }) });
  }
  return {
    cards: data.cards,
    // Large groups first, so their titles win when there isn't room for all of them.
    groups: [...groups.values()].sort((a, b) => b.cards.length - a.cards.length),
  };
}

/** The camera that shows a set of groups, or every group. */
export function fit(groups: Group[], width: number, height: number, closest = 1): Camera {
  if (groups.length === 0) return { x: 0, y: 0, scale: 1 };
  const left = Math.min(...groups.map((group) => group.left));
  const right = Math.max(...groups.map((group) => group.right));
  const top = Math.min(...groups.map((group) => group.top));
  const bottom = Math.max(...groups.map((group) => group.bottom));
  const scale = Math.min((width - 80) / (right - left), (height - 150) / (bottom - top), closest);
  return {
    x: (left + right) / 2,
    y: (top + bottom) / 2,
    scale: Math.max(MIN_SCALE, scale),
  };
}

export function cardAt(scene: Scene, x: number, y: number): Card | undefined {
  return scene.cards.find(
    (card) =>
      Math.abs(card.x - x) <= CARD.width / 2 && Math.abs(card.y - y) <= CARD.height / 2,
  );
}

/** The cross that removes a group without notes. */
const removeAt = (group: Group) => ({ x: group.right - 20, y: group.top + 20, size: 5 });

export function removedAt(scene: Scene, x: number, y: number): Group | undefined {
  return scene.groups.find((group) => {
    const cross = removeAt(group);
    return group.cards.length === 0 && Math.max(Math.abs(cross.x - x), Math.abs(cross.y - y)) <= 16;
  });
}

/** The group at a point, not counting notes that are being dragged away. */
export function groupAt(
  scene: Scene,
  x: number,
  y: number,
  without?: Set<number>,
): Group | undefined {
  const within = ({ left, top, right, bottom }: Group) =>
    x >= left - GAP && x <= right + GAP && y >= top - GAP && y <= bottom + GAP;
  return scene.groups.find((group) =>
    group.cards.length === 0 ? within(group) : group.cards.some(
      (card) =>
        !without?.has(card.id) &&
        Math.abs(card.x - x) <= CARD.width / 2 + GAP &&
        Math.abs(card.y - y) <= CARD.height / 2 + GAP,
    ),
  );
}

function wrap(context: CanvasRenderingContext2D, text: string, style: typeof FULL): string[] {
  context.font = style.font;
  const width = CARD.width - 2 * PADDING;
  const lines: string[] = [];
  for (const paragraph of text.split("\n")) {
    let line = "";
    for (let word of paragraph.split(/\s+/)) {
      const next = line ? `${line} ${word}` : word;
      if (context.measureText(next).width <= width) {
        line = next;
        continue;
      }
      if (line) lines.push(line);
      // A word wider than the card, such as a link, is cut across lines.
      while (word.length > 1 && context.measureText(word).width > width) {
        let end = word.length - 1;
        while (end > 1 && context.measureText(word.slice(0, end)).width > width) end -= 1;
        lines.push(word.slice(0, end));
        word = word.slice(end);
        if (lines.length > style.lines) break;
      }
      line = word;
      if (lines.length > style.lines) break;
    }
    lines.push(line);
    if (lines.length > style.lines) break;
  }
  if (lines.length > style.lines) {
    lines.length = style.lines;
    lines[style.lines - 1] = `${lines[style.lines - 1].slice(0, -1).trimEnd()}…`;
  }
  return lines;
}

export type View = {
  width: number;
  height: number;
  ratio: number;
  dark: boolean;
  /** The note that was open, and the one under the pointer. */
  current: number | null;
  hovered: number | null;
  selected: Set<number>;
  moving: Moving | null;
  /** The box being drawn to select notes, in window pixels. */
  box: Box | null;
};

export type Box = { left: number; top: number; right: number; bottom: number };

/** What is being dragged, and how far it is from its place. */
export type Moving = {
  ids: Set<number>;
  x: number;
  y: number;
  /** The group that the notes would join. */
  target: Group | null;
  /** The group that is being dragged as a whole, in place of notes. */
  whole: Group | null;
};

/** Where a group's title was drawn, in window pixels. */
export type Title = { group: Group; left: number; right: number; y: number };

export function draw(
  context: CanvasRenderingContext2D,
  scene: Scene,
  camera: Camera,
  view: View,
): Title[] {
  const { moving } = view;
  context.setTransform(view.ratio, 0, 0, view.ratio, 0, 0);
  context.fillStyle = (view.dark ? DARK : LIGHT).paper;
  context.fillRect(0, 0, view.width, view.height);
  if (!moving?.whole) return drawGroups(context, scene.groups, camera, view);

  // The group in hand goes above the others. Moving it is the same as looking from further away.
  const { id } = moving.whole;
  const titles = drawGroups(context, scene.groups.filter((group) => group.id !== id), camera, view);
  const held = scene.groups.filter((group) => group.id === id);
  const from = { ...camera, x: camera.x - moving.x, y: camera.y - moving.y };
  return [...titles, ...drawGroups(context, held, from, view)];
}

function drawGroups(
  context: CanvasRenderingContext2D,
  groups: Group[],
  camera: Camera,
  view: View,
): Title[] {
  const { width, height, ratio } = view;
  const { scale } = camera;
  const theme = view.dark ? DARK : LIGHT;
  const left = camera.x - width / 2 / scale;
  const top = camera.y - height / 2 / scale;
  const right = left + width / scale;
  const bottom = top + height / scale;
  const inCanvas = () =>
    context.setTransform(ratio * scale, 0, 0, ratio * scale, -left * scale * ratio, -top * scale * ratio);

  inCanvas();

  const { moving } = view;
  const near = groups.filter(
    (group) =>
      group.right + GAP > left &&
      group.left - GAP < right &&
      group.bottom + GAP > top &&
      group.top - GAP < bottom,
  );
  const seen = new Map<Group, Placed[]>();
  for (const group of near) {
    seen.set(
      group,
      group.cards.filter(
        (card) =>
          !moving?.ids.has(card.id) &&
          card.x + CARD.width / 2 + GAP > left &&
          card.x - CARD.width / 2 - GAP < right &&
          card.y + CARD.height / 2 + GAP > top &&
          card.y - CARD.height / 2 - GAP < bottom,
      ),
    );
  }

  const readable = scale >= READABLE;
  for (const [group, cards] of seen) {
    if (group.id !== null) {
      // The area behind a group is every card's shape, grown until neighbours touch.
      const hue = HUES[group.id % HUES.length];
      context.fillStyle = view.dark ? `hsl(${hue} 22% 17%)` : `hsl(${hue} 42% 92%)`;
      context.beginPath();
      for (const card of cards) {
        const x = card.x - CARD.width / 2 - GAP;
        const y = card.y - CARD.height / 2 - GAP;
        const w = CARD.width + 2 * GAP;
        const h = CARD.height + 2 * GAP;
        if (readable) context.roundRect(x, y, w, h, 32);
        else context.rect(x, y, w, h);
      }
      if (group.cards.length === 0) {
        const { left, top } = group;
        context.roundRect(left - GAP, top - GAP, CARD.width + 2 * GAP, CARD.height + 2 * GAP, 32);
      }
      context.fill();
    }
    if (group.cards.length === 0) {
      context.strokeStyle = theme.quiet;
      context.lineWidth = 1 / scale;
      context.setLineDash([6 / scale, 5 / scale]);
      context.beginPath();
      context.roundRect(group.left, group.top, CARD.width, CARD.height, 12);
      context.stroke();
      context.setLineDash([]);
      if (readable) {
        context.font = FULL.font;
        context.fillStyle = theme.quiet;
        context.textAlign = "center";
        context.textBaseline = "middle";
        context.fillText("Drag notes here", group.left + CARD.width / 2, group.top + CARD.height / 2);
        const { x, y, size } = removeAt(group);
        context.beginPath();
        context.moveTo(x - size, y - size);
        context.lineTo(x + size, y + size);
        context.moveTo(x + size, y - size);
        context.lineTo(x - size, y + size);
        context.lineWidth = 1.5;
        context.stroke();
      }
    }
    if (moving && moving.target === group) {
      context.strokeStyle = theme.accent;
      context.lineWidth = 2 / scale;
      context.beginPath();
      context.roundRect(
        group.left - GAP,
        group.top - GAP,
        group.right - group.left + 2 * GAP,
        group.bottom - group.top + 2 * GAP,
        32,
      );
      context.stroke();
    }
    const tinted = !readable && group.id !== null;
    const hue = HUES[(group.id ?? 0) % HUES.length];
    for (const done of [false, true]) {
      const alike = cards.filter((card) => card.done === done);
      if (alike.length === 0) continue;
      context.globalAlpha = done ? FADED : 1;
      context.beginPath();
      for (const card of alike) {
        const x = card.x - CARD.width / 2;
        const y = card.y - CARD.height / 2;
        if (readable) context.roundRect(x, y, CARD.width, CARD.height, 12);
        else context.rect(x, y, CARD.width, CARD.height);
      }
      context.fillStyle = tinted
        ? view.dark ? `hsl(${hue} 26% 36%)` : `hsl(${hue} 38% 76%)`
        : theme.card;
      context.fill();
      if (readable || group.id === null) {
        context.strokeStyle = theme.edge;
        context.lineWidth = 1 / scale;
        context.stroke();
      }
      context.globalAlpha = 1;
      if (done && !readable) {
        // Too small for text, so one line goes through the whole note.
        context.beginPath();
        for (const card of alike) {
          context.moveTo(card.x - CARD.width * 0.36, card.y);
          context.lineTo(card.x + CARD.width * 0.36, card.y);
        }
        context.strokeStyle = theme.quiet;
        context.lineWidth = 12;
        context.stroke();
      }
    }
  }

  context.textBaseline = "alphabetic";
  context.textAlign = "left";
  const outline = (card: Placed, color: string, width: number) => {
    context.strokeStyle = color;
    context.lineWidth = width / scale;
    context.beginPath();
    context.roundRect(card.x - CARD.width / 2, card.y - CARD.height / 2, CARD.width, CARD.height, 12);
    context.stroke();
  };
  const details = (card: Placed) => {
    if (view.selected.has(card.id) || card.id === view.current) outline(card, theme.accent, 2);
    else if (readable && card.id === view.hovered) outline(card, theme.quiet, 1);
    if (!readable) return;
    const full = scale >= FULL_TEXT;
    const style = full ? FULL : LARGE;
    const lines = full
      ? (card.full ??= wrap(context, card.text, FULL))
      : (card.large ??= wrap(context, card.text.split("\n", 1)[0], LARGE));
    context.font = style.font;
    context.fillStyle = theme.ink;
    if (card.done) context.globalAlpha = FADED;
    lines.forEach((line, index) => {
      const x = card.x - CARD.width / 2 + PADDING;
      const y = card.y - CARD.height / 2 + PADDING + style.line * (index + 0.75);
      context.fillText(line, x, y);
      if (!card.done) return;
      const through = y - style.line * 0.22;
      context.beginPath();
      context.moveTo(x, through);
      context.lineTo(x + context.measureText(line).width, through);
      context.strokeStyle = theme.ink;
      context.lineWidth = style.line / 14;
      context.stroke();
    });
    context.globalAlpha = 1;
  };
  for (const cards of seen.values()) cards.forEach(details);

  // Titles keep one size on screen, so they can be read however far out you are.
  context.setTransform(ratio, 0, 0, ratio, 0, 0);
  context.textAlign = "center";
  context.lineJoin = "round";
  const taken: Title[] = [];
  for (const group of near) {
    if (!group.title) continue;
    const size = group.id === null ? 14 : 17;
    context.font = `${group.id === null ? 400 : 600} ${size}px ${FAMILY}`;
    const half = context.measureText(group.title).width / 2;
    const across = (group.right - group.left) * scale;
    const middle = ((group.left + group.right) / 2 - left) * scale;
    // While part of a large group fills the window, its title stays in sight at the edge.
    const x =
      across > width
        ? Math.min(Math.max(width / 2, (group.left - left) * scale + half), (group.right - left) * scale - half)
        : middle;
    const edge = (group.top - GAP - top) * scale - TITLE_RISE;
    let y = Math.min(Math.max(edge, 58), (group.bottom - top) * scale - 8);
    if (y < 0 || y > height + size || x + half < 0 || x - half > width) continue;
    const clashes = () =>
      taken.some(
        (other) =>
          Math.abs(other.y - y) < 24 && other.left < x + half + 8 && other.right > x - half - 8,
      );
    const over = y > edge;
    if (clashes()) {
      // Try under the group before leaving the title out.
      if (over) continue;
      y = (group.bottom + GAP - top) * scale + size + 4;
      if (clashes()) continue;
    }
    taken.push({ group, left: x - half, right: x + half, y });
    if (over) {
      // The title is over the group's own notes, so it needs a background.
      context.fillStyle = theme.paper;
      context.strokeStyle = theme.edge;
      context.lineWidth = 1;
      context.beginPath();
      context.roundRect(x - half - 12, y - 21, 2 * half + 24, 30, 15);
      context.fill();
      context.stroke();
    } else {
      context.strokeStyle = theme.paper;
      context.lineWidth = 5;
      context.strokeText(group.title, x, y);
    }
    context.fillStyle = group.id === null ? theme.quiet : theme.ink;
    context.fillText(group.title, x, y);
  }

  if (moving && !moving.whole) {
    // Above everything else, titles included.
    inCanvas();
    context.translate(moving.x, moving.y);
    context.textAlign = "left";
    const cards = groups.flatMap((group) => group.cards);
    for (const card of cards.filter((other) => moving.ids.has(other.id))) {
      context.fillStyle = theme.card;
      context.shadowColor = "rgb(0 0 0 / 0.25)";
      context.shadowBlur = 16 * ratio;
      context.beginPath();
      context.roundRect(card.x - CARD.width / 2, card.y - CARD.height / 2, CARD.width, CARD.height, 12);
      context.fill();
      context.shadowColor = "transparent";
      details(card);
    }
  }
  if (view.box) {
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.strokeStyle = theme.accent;
    context.lineWidth = 1;
    const { bottom, left, right, top } = view.box;
    context.strokeRect(left, top, right - left, bottom - top);
  }
  return taken;
}
