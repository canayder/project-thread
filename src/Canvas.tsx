import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import ClusterMenu from "./ClusterMenu";
import NoteMenu from "./NoteMenu";
import { words } from "./words";
import {
  buildScene,
  cardAt,
  draw,
  fit,
  groupAt,
  opening as openingView,
  removedAt,
  CARD,
  GAP,
  MAX_SCALE,
  MIN_SCALE,
  READABLE,
  TITLE_RISE,
  type Box,
  type Camera,
  type CanvasData,
  type Group,
  type Moving,
  type Placed,
  type Title,
} from "./scene";

type Props = {
  data: CanvasData;
  /** The note that was open, where the view starts. */
  current: number | null;
  onOpen: (id: number) => void;
  onMove: (ids: number[], target: Target, x: number, y: number) => Promise<void>;
  /** Moves a whole group by a distance, or the loose notes when there is no id. */
  onMoveGroup: (id: number | null, x: number, y: number) => Promise<void>;
  onMark: (ids: number[], done: boolean) => void;
  onDelete: (ids: number[]) => void;
  onRename: (id: number, title: string) => void;
  onAdd: (title: string, x: number, y: number) => void;
  onList: (id: number, listed: boolean) => void;
  onCopyGroup: (id: number) => void;
  onExportGroup: (id: number) => void;
  /** Deletes a group with these notes, which are all that someone was warned about. */
  onDeleteGroup: (id: number, notes: number[]) => void;
  onRemoveExamples: () => void;
  /** What just worked, if anything. */
  said: string | null;
};

/** The notes, or the whole group, that were right-clicked, and where in the window. */
type Asked = { cards: Placed[]; group: Group | null; x: number; y: number };

/** The title being typed, in window pixels. A new group has no id, and goes to `at`. */
type Naming = {
  id: number | null;
  title: string;
  x: number;
  y: number;
  empty: boolean;
  at: { x: number; y: number };
};

/** Where notes are dropped: a group, a new one, or among the loose notes. */
export type Target = "new" | "loose" | { group: number };

/** What a press of the mouse has turned into so far. */
type Press = {
  x: number;
  y: number;
  dragged: boolean;
  /** The note it began on, which a drag moves. */
  card: Placed | null;
  /** The group whose title it began on, which a drag moves as a whole. */
  group: Group | null;
  /** Where in the canvas it began. */
  from: { x: number; y: number };
  /** With Shift, a drag draws a box around notes, added to these. */
  kept: Set<number> | null;
};

const MOVE_TIME = 260;
/** A press that travels further than this is a drag, not a click. */
const CLICK_SLACK = 4;
/** Further out than this, notes are too small to pick up, and a drag moves the view. */
const MOVABLE = 0.12;
/** Holding notes this close to the edge of the window moves the view along. */
const EDGE = 36;

const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export default function Canvas({
  data,
  current,
  onAdd,
  onCopyGroup,
  onDelete,
  onDeleteGroup,
  onExportGroup,
  onList,
  onMark,
  onMove,
  onMoveGroup,
  onOpen,
  onRemoveExamples,
  onRename,
  said,
}: Props) {
  const element = useRef<HTMLCanvasElement>(null);
  const scene = useMemo(() => buildScene(data), [data]);
  /** What to draw, for a movement that started before the notes were arranged again. */
  const shown = useRef({ scene, current });
  shown.current = { scene, current };
  const camera = useRef<Camera>({ x: 0, y: 0, scale: 1 });
  /** What the view opened on, until someone moves it, so that it can follow notes that move. */
  const following = useRef<Camera | null>(null);
  const hovered = useRef<number | null>(null);
  const frame = useRef(0);
  const move = useRef(0);
  const press = useRef<Press | null>(null);
  const selected = useRef(new Set<number>());
  const moving = useRef<Moving | null>(null);
  const box = useRef<Box | null>(null);
  const edge = useRef(0);
  const opened = useRef(false);
  const opening = useRef(false);
  const titles = useRef<Title[]>([]);
  /** The group that was just turned into a list or back. */
  const turned = useRef<number | null>(null);
  /** The examples were just removed, so the view may be of nothing. */
  const removed = useRef(false);
  const [cursor, setCursor] = useState("default");
  const [naming, setNaming] = useState<Naming | null>(null);
  const [asked, setAsked] = useState<Asked | null>(null);
  /** The same, for what runs outside of React's own events. */
  const asking = useRef(asked);
  asking.current = asked;

  const redraw = useCallback(() => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      const canvas = element.current;
      const context = canvas?.getContext("2d", { alpha: false });
      if (!canvas || !context) return;
      const ratio = window.devicePixelRatio;
      const width = canvas.clientWidth;
      const height = canvas.clientHeight;
      if (canvas.width !== Math.round(width * ratio) || canvas.height !== Math.round(height * ratio)) {
        canvas.width = Math.round(width * ratio);
        canvas.height = Math.round(height * ratio);
      }
      titles.current = draw(context, shown.current.scene, camera.current, {
        width,
        height,
        ratio,
        dark: window.matchMedia("(prefers-color-scheme: dark)").matches,
        current: shown.current.current,
        hovered: hovered.current,
        // While there is a menu, it shows which notes that is about.
        selected: asking.current
          ? new Set(asking.current.cards.map((card) => card.id))
          : selected.current,
        asked: asking.current?.group?.id ?? null,
        moving: moving.current,
        box: box.current,
      });
    });
  }, []);

  const moveTo = useCallback(
    (target: Camera, after?: () => void) => {
      cancelAnimationFrame(move.current);
      const from = { ...camera.current };
      const start = performance.now();
      const tick = (now: number) => {
        const passed = still() ? 1 : Math.min(1, Math.max(0, now - start) / MOVE_TIME);
        const eased = 1 - (1 - passed) ** 3;
        const scale = from.scale * (target.scale / from.scale) ** eased;
        // Tie the sideways movement to the zoom, so the view heads straight for its target.
        const travelled =
          Math.abs(target.scale - from.scale) < 1e-6
            ? eased
            : (1 / from.scale - 1 / scale) / (1 / from.scale - 1 / target.scale);
        camera.current = {
          x: from.x + (target.x - from.x) * travelled,
          y: from.y + (target.y - from.y) * travelled,
          scale,
        };
        redraw();
        if (passed < 1) move.current = requestAnimationFrame(tick);
        else after?.();
      };
      move.current = requestAnimationFrame(tick);
    },
    [redraw],
  );

  /** The canvas point under a point in the window. */
  const locate = useCallback((x: number, y: number) => {
    const { clientWidth, clientHeight } = element.current!;
    const { x: middleX, y: middleY, scale } = camera.current;
    return {
      x: middleX + (x - clientWidth / 2) / scale,
      y: middleY + (y - clientHeight / 2) / scale,
    };
  }, []);

  /** The note or group that a click at a point in the window would go to. */
  const targetAt = useCallback(
    (x: number, y: number): { card?: Placed; group?: Group; title?: Title } => {
      const title = titles.current.find(
        (other) => x > other.left - 8 && x < other.right + 8 && y > other.y - 20 && y < other.y + 8,
      );
      if (title) return { group: title.group, title };
      const point = locate(x, y);
      // Too far out to tell notes apart, so a click goes closer first.
      if (camera.current.scale < READABLE) return { group: groupAt(scene, point.x, point.y) };
      return { card: cardAt(scene, point.x, point.y) };
    },
    [locate, scene],
  );

  /** The note at a point in the window, however small it is. */
  const cardUnder = (x: number, y: number) => {
    if (targetAt(x, y).title) return null;
    const point = locate(x, y);
    const card = cardAt(scene, point.x, point.y);
    // The lines of a list are too thin to pick one from far away.
    return card && !(card.row && camera.current.scale < READABLE) ? card : null;
  };

  const openCard = useCallback(
    (id: number) => {
      const card = scene.cards.find((other) => other.id === id);
      if (!card || opening.current) return;
      opening.current = true;
      const scale = element.current!.clientWidth / card.width;
      moveTo({ x: card.x, y: card.y, scale }, () => onOpen(id));
    },
    [moveTo, onOpen, scene],
  );

  /** Lets go of notes, or of a box around them, without doing anything. */
  const drop = useCallback(() => {
    cancelAnimationFrame(edge.current);
    press.current = null;
    moving.current = null;
    box.current = null;
    redraw();
  }, [redraw]);

  /** Moves the notes in hand, or the edge of the box, to the pointer. */
  const drag = useCallback(
    (x: number, y: number) => {
      const pressed = press.current;
      if (!pressed) return;
      const point = locate(x, y);
      if (pressed.kept) {
        const inside = {
          left: Math.min(pressed.from.x, point.x),
          top: Math.min(pressed.from.y, point.y),
          right: Math.max(pressed.from.x, point.x),
          bottom: Math.max(pressed.from.y, point.y),
        };
        box.current = {
          left: Math.min(pressed.x, x),
          top: Math.min(pressed.y, y),
          right: Math.max(pressed.x, x),
          bottom: Math.max(pressed.y, y),
        };
        selected.current = new Set(pressed.kept);
        for (const card of scene.cards) {
          const touched =
            card.x + card.width / 2 > inside.left &&
            card.x - card.width / 2 < inside.right &&
            card.y + card.height / 2 > inside.top &&
            card.y - card.height / 2 < inside.bottom;
          if (touched) selected.current.add(card.id);
        }
      } else if (moving.current) {
        moving.current.x = point.x - pressed.from.x;
        moving.current.y = point.y - pressed.from.y;
        if (!moving.current.whole) {
          moving.current.target = groupAt(scene, point.x, point.y, moving.current.ids) ?? null;
        }
      }
      redraw();
    },
    [locate, redraw, scene],
  );

  /** Puts the notes or the group in hand where they are. */
  const place = useCallback(
    (card: Placed | null) => {
      const held = moving.current;
      const pressed = press.current;
      press.current = null;
      cancelAnimationFrame(edge.current);
      if (!held) return;
      // Everything stays under the pointer until the canvas has its new places.
      const letGo = () => {
        if (moving.current === held) moving.current = null;
        redraw();
      };
      if (held.whole) return void onMoveGroup(held.whole.id, held.x, held.y).finally(letGo);
      if (!card || !pressed) return drop();
      const from = scene.cards.filter((other) => held.ids.has(other.id));
      const { group } = from[0];
      const together = from.every((other) => other.group === group);
      const home = scene.groups.find((other) => other.id === group);
      let target: Target;
      if (held.target) {
        if (together && held.target.id === group) return drop();
        target = held.target.id === null ? "loose" : { group: held.target.id };
      } else if (together && group !== null && home?.cards.length === from.length) {
        // The whole group moves, and stays the same group.
        target = { group };
      } else {
        target = "new";
      }
      const ids = [card.id, ...from.map((other) => other.id).filter((id) => id !== card.id)];
      selected.current = new Set();
      // A line of a list is much wider than a card, so there the pointer says where it goes.
      const { x, y } = card.row ? pressed.from : card;
      void onMove(ids, target, x + held.x, y + held.y).finally(letGo);
    },
    [drop, onMove, onMoveGroup, redraw, scene],
  );

  const zoom = useCallback(
    (factor: number, x: number, y: number) => {
      if (opening.current) return;
      following.current = null;
      const point = locate(x, y);
      const before = camera.current;
      if (factor > 1 && before.scale >= MAX_SCALE * 0.95) {
        // Going further in than the closest view means going into the note.
        const card = cardAt(scene, point.x, point.y);
        if (card) openCard(card.id);
        return;
      }
      cancelAnimationFrame(move.current);
      const scale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, before.scale * factor));
      const kept = before.scale / scale;
      camera.current = {
        x: point.x + (before.x - point.x) * kept,
        y: point.y + (before.y - point.y) * kept,
        scale,
      };
      redraw();
    },
    [locate, openCard, redraw, scene],
  );

  useEffect(() => {
    const canvas = element.current!;
    const { clientWidth: width, clientHeight: height } = canvas;
    const card = scene.cards.find((other) => other.id === current);
    if (opened.current) {
      const { current: id } = turned;
      turned.current = null;
      // The loose notes have no id either, and are never turned into a list.
      const group = id === null ? undefined : scene.groups.find((other) => other.id === id);
      if (group) {
        // A list is elsewhere than its cards were, so its start may have gone out of sight.
        const { x, y, scale } = camera.current;
        const middle = (group.left + group.right) / 2;
        const start = (group.top - y) * scale + height / 2;
        if (Math.abs(middle - x) * scale > width / 2 || start < 0 || start > height - 40) {
          following.current = null;
          moveTo({ x: middle, y: group.top + (height / 2 - 100) / scale, scale });
          return;
        }
      }
      // The notes were arranged again. Only follow them until someone has moved the view.
      const before = following.current;
      const target = openingView(scene, card, data.examples.length > 0, width, height);
      const moved =
        before && (before.x !== target.x || before.y !== target.y || before.scale !== target.scale);
      if (moved || removed.current) {
        removed.current = false;
        following.current = target;
        moveTo(target);
      } else {
        redraw();
      }
      return;
    }
    opened.current = true;
    canvas.focus();
    const target = openingView(scene, card, data.examples.length > 0, width, height);
    camera.current = card
      ? { x: card.x, y: card.y, scale: width / card.width }
      : { ...target, scale: target.scale * 1.25 };
    following.current = target;
    moveTo(target);
  }, [current, data, moveTo, redraw, scene]);

  const hadMenu = useRef(false);
  useEffect(() => {
    // Shows or lets go of the notes that the menu is about.
    redraw();
    // The canvas can't have the keyboard before the box that asks about deleting is gone.
    if (hadMenu.current && !asked) element.current?.focus();
    hadMenu.current = asked !== null;
  }, [asked, redraw]);

  useEffect(
    () => () => {
      cancelAnimationFrame(move.current);
      cancelAnimationFrame(edge.current);
      opened.current = false;
    },
    [],
  );

  useEffect(() => {
    const canvas = element.current!;
    const resized = new ResizeObserver(redraw);
    resized.observe(canvas);
    const scheme = window.matchMedia("(prefers-color-scheme: dark)");
    scheme.addEventListener("change", redraw);

    // React listens for the wheel passively, which would let the page scroll as well.
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      setAsked(null);
      const lines = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 33 : 1;
      // A pinch arrives as small steps with Ctrl held.
      const speed = event.ctrlKey && Math.abs(event.deltaY) < 50 ? 0.01 : 0.002;
      zoom(Math.exp(-event.deltaY * lines * speed), event.offsetX, event.offsetY);
    };
    canvas.addEventListener("wheel", onWheel, { passive: false });

    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (asking.current) {
        event.stopImmediatePropagation();
        event.preventDefault();
        setAsked(null);
        return;
      }
      if (!selected.current.size && !moving.current && !box.current) return;
      // Goes no further, where it would leave the canvas.
      event.stopImmediatePropagation();
      event.preventDefault();
      selected.current = new Set();
      drop();
    };
    window.addEventListener("keydown", onEscape, { capture: true });

    const onKeyDown = (event: KeyboardEvent) => {
      const middle = [canvas.clientWidth / 2, canvas.clientHeight / 2] as const;
      const step = 80 / camera.current.scale;
      const { x, y, scale } = camera.current;
      const keys: Record<string, () => void> = {
        "+": () => zoom(1.3, ...middle),
        "=": () => zoom(1.3, ...middle),
        "-": () => zoom(1 / 1.3, ...middle),
        "0": () => moveTo(fit(scene.groups, canvas.clientWidth, canvas.clientHeight)),
        ArrowLeft: () => moveTo({ x: x - step, y, scale }),
        ArrowRight: () => moveTo({ x: x + step, y, scale }),
        ArrowUp: () => moveTo({ x, y: y - step, scale }),
        ArrowDown: () => moveTo({ x, y: y + step, scale }),
      };
      const action = keys[event.key];
      if (!action || event.altKey || opening.current) return;
      event.preventDefault();
      following.current = null;
      action();
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      resized.disconnect();
      scheme.removeEventListener("change", redraw);
      canvas.removeEventListener("wheel", onWheel);
      window.removeEventListener("keydown", onEscape, { capture: true });
      window.removeEventListener("keydown", onKeyDown);
      cancelAnimationFrame(frame.current);
      frame.current = 0;
    };
  }, [drop, moveTo, redraw, scene, zoom]);

  /** Moves the view along while notes are held at the edge of the window. */
  const followEdge = (x: number, y: number) => {
    cancelAnimationFrame(edge.current);
    const { clientWidth, clientHeight } = element.current!;
    const past = (at: number, size: number) =>
      Math.min(0, at - EDGE) + Math.max(0, at - (size - EDGE));
    const across = Math.max(-EDGE, Math.min(EDGE, past(x, clientWidth)));
    const down = Math.max(-EDGE, Math.min(EDGE, past(y, clientHeight)));
    if (!across && !down) return;
    const tick = () => {
      if (!moving.current || !press.current) return;
      const { scale } = camera.current;
      camera.current = {
        x: camera.current.x + (across * 0.3) / scale,
        y: camera.current.y + (down * 0.3) / scale,
        scale,
      };
      drag(x, y);
      edge.current = requestAnimationFrame(tick);
    };
    edge.current = requestAnimationFrame(tick);
  };

  const onPointerDown = (event: PointerEvent<HTMLCanvasElement>) => {
    if (event.button !== 0 || opening.current || moving.current) return;
    // A click beside the menu only closes it.
    if (asked) return setAsked(null);
    cancelAnimationFrame(move.current);
    following.current = null;
    event.currentTarget.setPointerCapture(event.pointerId);
    const { offsetX: x, offsetY: y } = event.nativeEvent;
    press.current = {
      x,
      y,
      dragged: false,
      card: camera.current.scale < MOVABLE ? null : cardUnder(x, y),
      group: targetAt(x, y).title?.group ?? null,
      from: locate(x, y),
      kept: event.shiftKey ? new Set(selected.current) : null,
    };
  };

  const onPointerMove = (event: PointerEvent<HTMLCanvasElement>) => {
    const { offsetX: x, offsetY: y } = event.nativeEvent;
    const pressed = press.current;
    if (!pressed) {
      const target = targetAt(x, y);
      const named = target.title && target.group?.id !== null;
      setCursor(named ? "text" : target.card || target.group ? "pointer" : "grab");
      const card = target.card?.id ?? null;
      if (hovered.current !== card) {
        hovered.current = card;
        redraw();
      }
      return;
    }
    const across = x - pressed.x;
    const down = y - pressed.y;
    if (!pressed.dragged) {
      if (Math.hypot(across, down) < CLICK_SLACK) return;
      pressed.dragged = true;
      setCursor(pressed.kept ? "crosshair" : "grabbing");
      const { card, group } = pressed;
      if (group && !pressed.kept) {
        moving.current = { ids: new Set(), x: 0, y: 0, target: null, whole: group };
      } else if (card && !pressed.kept) {
        if (!selected.current.has(card.id)) selected.current = new Set();
        const ids = selected.current.size ? new Set(selected.current) : new Set([card.id]);
        moving.current = { ids, x: 0, y: 0, target: null, whole: null };
      }
    }
    if (pressed.kept || moving.current) {
      drag(x, y);
      if (moving.current) followEdge(x, y);
      return;
    }
    const { scale } = camera.current;
    camera.current = {
      x: camera.current.x - across / scale,
      y: camera.current.y - down / scale,
      scale,
    };
    press.current = { ...pressed, x, y };
    redraw();
  };

  const onPointerUp = (event: PointerEvent<HTMLCanvasElement>) => {
    const pressed = press.current;
    if (!pressed) return;
    setCursor("grab");
    if (moving.current) return place(pressed.card);
    drop();
    if (pressed.dragged) return;
    const { offsetX, offsetY } = event.nativeEvent;
    if (event.ctrlKey || event.shiftKey) {
      const id = pressed.card?.id;
      if (id !== undefined && !selected.current.delete(id)) selected.current.add(id);
      return redraw();
    }
    const target = targetAt(offsetX, offsetY);
    if (target.card) return openCard(target.card.id);
    selected.current = new Set();
    const point = locate(offsetX, offsetY);
    const removed = camera.current.scale >= READABLE && removedAt(scene, point.x, point.y);
    if (removed && removed.id !== null) return onRename(removed.id, "");
    if (!target.group) return redraw();
    if (target.title && target.group.id !== null) {
      const { left, right, y } = target.title;
      const { cards, id, title } = target.group;
      setNaming({ id, title, x: (left + right) / 2, y, empty: cards.length === 0, at: point });
      return;
    }
    const { clientWidth, clientHeight } = event.currentTarget;
    const whole = fit([target.group], clientWidth, clientHeight);
    moveTo(whole.scale >= READABLE ? whole : { ...point, scale: READABLE * 1.5 });
  };

  /**
   * Offers what can be done with a note, or with all selected notes if it is one of them. Beside
   * the notes, it is about the whole group.
   */
  const onContextMenu = (event: MouseEvent<HTMLCanvasElement>) => {
    // The browser's own menu is of no use here.
    event.preventDefault();
    if (opening.current || moving.current || press.current?.dragged) return;
    // Holding a finger on a note gets here too, and is not a click any more.
    drop();
    cancelAnimationFrame(move.current);
    following.current = null;
    const { offsetX: x, offsetY: y } = event.nativeEvent;
    const card = cardUnder(x, y);
    if (!card) {
      const { title } = targetAt(x, y);
      const point = locate(x, y);
      const group = title ? title.group : groupAt(scene, point.x, point.y);
      return setAsked(group && group.id !== null ? { cards: [], group, x, y } : null);
    }
    if (!selected.current.has(card.id)) selected.current = new Set();
    const cards = selected.current.size
      ? scene.cards.filter((other) => selected.current.has(other.id))
      : [card];
    setAsked({ cards, group: null, x, y });
  };

  /** Closes the menu of a group, and does what was chosen in it. */
  const answerFor = (action: (id: number, group: Group) => void) => {
    if (!asked?.group || asked.group.id === null) return;
    setAsked(null);
    action(asked.group.id, asked.group);
  };

  /** Closes the menu, and does what was chosen in it. */
  const answer = (action?: (ids: number[]) => void) => {
    if (!asked) return;
    setAsked(null);
    if (!action) return;
    selected.current = new Set();
    action(asked.cards.map((card) => card.id));
  };

  /** Asks for the title of a new group, where there is nothing yet. */
  const onDoubleClick = (event: MouseEvent<HTMLCanvasElement>) => {
    const { offsetX: x, offsetY: y } = event.nativeEvent;
    const point = locate(x, y);
    if (opening.current || targetAt(x, y).title || groupAt(scene, point.x, point.y)) return;
    cancelAnimationFrame(move.current);
    // The title stays where it is typed, and the notes go below it.
    const down = CARD.height / 2 + GAP + TITLE_RISE / camera.current.scale;
    setNaming({ id: null, title: "", x, y, empty: true, at: { x: point.x, y: point.y + down } });
  };

  return (
    <>
      <canvas
        aria-label="All notes, by group"
        className="canvas"
        onContextMenu={onContextMenu}
        onDoubleClick={onDoubleClick}
        onPointerCancel={drop}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        ref={element}
        style={{ cursor }}
        tabIndex={0}
      />
      {asked && !asked.group && (
        <NoteMenu
          cards={asked.cards}
          key={`${asked.x} ${asked.y}`}
          onClose={() => answer()}
          onDelete={() => answer(onDelete)}
          onMark={(done) => answer((ids) => onMark(ids, done))}
          x={asked.x}
          y={asked.y}
        />
      )}
      {asked?.group && (
        <ClusterMenu
          group={asked.group}
          key={`${asked.x} ${asked.y}`}
          onClose={() => setAsked(null)}
          onCopy={() => answerFor(onCopyGroup)}
          onDelete={() =>
            answerFor((id, { cards }) => {
              selected.current = new Set();
              onDeleteGroup(id, cards.map((card) => card.id));
            })
          }
          onExport={() => answerFor(onExportGroup)}
          onList={(listed) =>
            answerFor((id) => {
              turned.current = id;
              onList(id, listed);
            })
          }
          x={asked.x}
          y={asked.y}
        />
      )}
      {naming && (
        <input
          aria-label="Cluster title"
          autoFocus
          className="title"
          defaultValue={naming.title}
          key={naming.id ?? "new"}
          maxLength={60}
          onBlur={(event) => {
            const title = event.target.value.trim();
            setNaming(null);
            if (title === naming.title) return;
            if (naming.id === null) onAdd(title, naming.at.x, naming.at.y);
            else onRename(naming.id, title);
          }}
          onFocus={(event) => event.target.select()}
          onKeyDown={(event) => {
            // Letters and arrows are for the title, not for the canvas.
            event.stopPropagation();
            if (event.key === "Escape") event.currentTarget.value = naming.title;
            if (event.key === "Enter" || event.key === "Escape") {
              event.preventDefault();
              element.current?.focus();
            }
          }}
          placeholder={naming.empty ? "Title" : "Automatic title"}
          style={{ left: `clamp(136px, ${naming.x}px, 100% - 136px)`, top: naming.y - 24 }}
        />
      )}
      <div aria-live="polite">
        {said !== null ? (
          <p className="said">{said}</p>
        ) : data.examples.length > 0 ? (
          <p className="said">
            <span>{words.examples}</span>
            <button
              onClick={() => {
                removed.current = true;
                selected.current = new Set();
                element.current?.focus();
                onRemoveExamples();
              }}
              type="button"
            >
              {words.removeExamples}
            </button>
          </p>
        ) : (
          scene.groups.every((group) => group.id === null) && (
            <p className="said">{words.noGroups}</p>
          )
        )}
      </div>
    </>
  );
}
