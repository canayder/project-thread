import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  buildScene,
  cardAt,
  draw,
  fit,
  groupAt,
  CARD,
  MAX_SCALE,
  MIN_SCALE,
  READABLE,
  type Camera,
  type CanvasData,
  type Group,
  type Title,
} from "./scene";

type Props = {
  data: CanvasData;
  /** The note that was open, where the view starts. */
  current: number | null;
  onOpen: (id: number) => void;
};

const MOVE_TIME = 260;
/** A press that travels further than this is a drag, not a click. */
const CLICK_SLACK = 4;

const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export default function Canvas({ data, current, onOpen }: Props) {
  const element = useRef<HTMLCanvasElement>(null);
  const scene = useMemo(() => buildScene(data), [data]);
  /** What to draw, for a movement that started before the notes were arranged again. */
  const shown = useRef({ scene, current });
  shown.current = { scene, current };
  const camera = useRef<Camera>({ x: 0, y: 0, scale: 1 });
  /** Where the view is headed until someone moves it, so that it can follow the current note. */
  const following = useRef<Camera | null>(null);
  const hovered = useRef<number | null>(null);
  const frame = useRef(0);
  const move = useRef(0);
  const press = useRef<{ x: number; y: number; dragged: boolean } | null>(null);
  const opened = useRef(false);
  const opening = useRef(false);
  const titles = useRef<Title[]>([]);
  const [cursor, setCursor] = useState("default");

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
    (x: number, y: number): { card?: number; group?: Group } => {
      const title = titles.current.find(
        (other) => x > other.left - 8 && x < other.right + 8 && y > other.y - 20 && y < other.y + 8,
      );
      if (title) return { group: title.group };
      const point = locate(x, y);
      // Too far out to tell notes apart, so a click goes closer first.
      if (camera.current.scale < READABLE) return { group: groupAt(scene, point.x, point.y) };
      return { card: cardAt(scene, point.x, point.y)?.id };
    },
    [locate, scene],
  );

  const openCard = useCallback(
    (id: number) => {
      const card = scene.cards.find((other) => other.id === id);
      if (!card || opening.current) return;
      opening.current = true;
      const scale = element.current!.clientWidth / CARD.width;
      moveTo({ x: card.x, y: card.y, scale }, () => onOpen(id));
    },
    [moveTo, onOpen, scene],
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
      // The notes were arranged again. Only follow the note this view was opened on.
      const before = following.current;
      if (card && before && (before.x !== card.x || before.y !== card.y)) {
        following.current = { x: card.x, y: card.y, scale: before.scale };
        moveTo(following.current);
      } else {
        redraw();
      }
      return;
    }
    opened.current = true;
    canvas.focus();
    if (card) {
      camera.current = { x: card.x, y: card.y, scale: width / CARD.width };
      following.current = { x: card.x, y: card.y, scale: 0.8 };
      moveTo(following.current);
    } else {
      const all = fit(scene.groups, width, height);
      camera.current = { ...all, scale: all.scale * 1.25 };
      moveTo(all);
    }
  }, [current, moveTo, redraw, scene]);

  useEffect(
    () => () => {
      cancelAnimationFrame(move.current);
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
      const lines = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 33 : 1;
      // A pinch arrives as small steps with Ctrl held.
      const speed = event.ctrlKey && Math.abs(event.deltaY) < 50 ? 0.01 : 0.002;
      zoom(Math.exp(-event.deltaY * lines * speed), event.offsetX, event.offsetY);
    };
    canvas.addEventListener("wheel", onWheel, { passive: false });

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
      window.removeEventListener("keydown", onKeyDown);
      cancelAnimationFrame(frame.current);
      frame.current = 0;
    };
  }, [moveTo, redraw, scene, zoom]);

  return (
    <canvas
      aria-label="All notes, by group"
      className="canvas"
      onPointerDown={(event) => {
        if (event.button !== 0 || opening.current) return;
        cancelAnimationFrame(move.current);
        following.current = null;
        event.currentTarget.setPointerCapture(event.pointerId);
        press.current = { x: event.clientX, y: event.clientY, dragged: false };
      }}
      onPointerMove={(event) => {
        const pressed = press.current;
        if (pressed) {
          const x = event.clientX - pressed.x;
          const y = event.clientY - pressed.y;
          if (!pressed.dragged && Math.hypot(x, y) < CLICK_SLACK) return;
          press.current = { x: event.clientX, y: event.clientY, dragged: true };
          const { scale } = camera.current;
          camera.current = {
            x: camera.current.x - x / scale,
            y: camera.current.y - y / scale,
            scale,
          };
          setCursor("grabbing");
          redraw();
          return;
        }
        const target = targetAt(event.nativeEvent.offsetX, event.nativeEvent.offsetY);
        setCursor(target.card !== undefined || target.group ? "pointer" : "grab");
        if (hovered.current !== (target.card ?? null)) {
          hovered.current = target.card ?? null;
          redraw();
        }
      }}
      onPointerUp={(event) => {
        const pressed = press.current;
        press.current = null;
        if (!pressed) return;
        setCursor("grab");
        if (pressed.dragged) return;
        const { offsetX, offsetY } = event.nativeEvent;
        const target = targetAt(offsetX, offsetY);
        if (target.card !== undefined) return openCard(target.card);
        if (!target.group) return;
        const { clientWidth, clientHeight } = event.currentTarget;
        const whole = fit([target.group], clientWidth, clientHeight);
        const point = locate(offsetX, offsetY);
        moveTo(whole.scale >= READABLE ? whole : { ...point, scale: READABLE * 1.5 });
      }}
      onPointerCancel={() => {
        press.current = null;
      }}
      ref={element}
      style={{ cursor }}
      tabIndex={0}
    />
  );
}
