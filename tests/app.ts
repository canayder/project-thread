import { test as base, expect, type Page } from "@playwright/test";
import {
  buildScene,
  fit,
  type Camera,
  type CanvasData,
  type Card,
  type Group,
  type Scene,
} from "../src/scene";

export { expect };

type Call = { command: string; details: Record<string, unknown> };
/** Notes are not done unless a test says so. */
type Note = Omit<Card, "done"> & { done?: boolean };
type Setup = {
  cards?: Note[];
  titles?: Record<string, string>;
  empty?: CanvasData["empty"];
  listed?: number[];
  examples?: number[];
  reminders?: { id: number; text: string }[];
  /** How much has to be fetched before the microphone works, in bytes. */
  missing?: number;
  start?: { note?: number | null; pinned?: boolean; transparency?: number; welcome?: boolean };
};

/** What the page sees of the app: the notes, the answers it gave, and the text on the canvas. */
declare global {
  interface Window {
    app: {
      cards: Card[];
      titles: Record<string, string>;
      empty: CanvasData["empty"];
      listed: number[];
      examples: number[];
      /** The name of the file that the dialog for exporting answers with. */
      file: string | null;
      calls: Call[];
      drawn: string[];
      failing: string | null;
      missing: number | null;
      emit: (event: string, payload: unknown) => void;
    };
  }
}

/** Two groups side by side, and a loose note below them. */
export const NOTES: Required<Pick<Setup, "cards" | "titles">> = {
  cards: [
    { id: 1, text: "hello mars", group: 1, x: 0, y: 0 },
    { id: 2, text: "planets", group: 1, x: 264, y: 0 },
    { id: 3, text: "space", group: 1, x: 0, y: 184 },
    { id: 4, text: "test note", group: 2, x: 1056, y: 0 },
    { id: 5, text: "testing", group: 2, x: 1320, y: 0 },
    { id: 6, text: "dentist", group: null, x: 0, y: 920 },
  ],
  titles: { 1: "Space", 2: "Tests" },
};

/** Stands in for the Rust side. It keeps notes and places, and does no grouping of its own. */
function pretend(setup: Setup) {
  const { titles = {}, empty = [], listed = [], examples = [], start = {} } = setup;
  const cards = (setup.cards ?? []).map((card) => ({ done: false, ...card }));
  let { reminders = [] } = setup;
  const callbacks: ((message: unknown) => void)[] = [];
  const listeners = new Map<number, { event: string; handler: number }>();
  const app = {
    cards,
    titles,
    empty,
    listed,
    examples,
    file: null,
    calls: [] as Call[],
    drawn: [] as string[],
    failing: null,
    missing: setup.missing ?? null,
    emit(event: string, payload: unknown) {
      for (const [id, listener] of listeners) {
        if (listener.event === event) callbacks[listener.handler]({ event, id, payload });
      }
    },
  };
  window.app = app;
  let next = Math.max(0, ...cards.map((card) => card.id)) + 1;
  const canvas = () => {
    const { cards, empty, listed, titles } = app;
    const examples = app.examples.filter((id) => cards.some((card) => card.id === id));
    return structuredClone({ cards, empty, examples, listed, titles });
  };
  const read = (card?: Card) => (card ? { id: card.id, content: card.text } : null);
  let deleted: Card | undefined;
  const answers: Record<string, (details: any) => unknown> = {
    page_ready: () => ({ note: null, pinned: false, taken: null, transparency: 0, welcome: false, ...start }),
    save_note: ({ id, content }) => {
      const note = app.cards.find((other) => other.id === id);
      if (note) note.text = content;
      else if (content.trim()) {
        app.cards.push({ id: next, text: content, group: null, x: 0, y: 1840 + 184 * next, done: false });
        return next++;
      }
      return id;
    },
    read_note: ({ id }) => read(app.cards.find((card) => card.id === id)),
    older_note: ({ id }) => read(app.cards.findLast((card) => id === null || card.id < id)),
    newer_note: ({ id }) => read(app.cards.find((card) => card.id > id)),
    delete_note: ({ id }) => {
      deleted = app.cards.find((card) => card.id === id);
      app.cards = app.cards.filter((card) => card !== deleted);
    },
    restore_note: () => {
      app.cards.push(deleted!);
      return read(deleted);
    },
    // Every other note with the last word of the page.
    matching_notes: ({ text, exclude }) => {
      const word = text.trim().split(/\s+/).pop();
      const found = app.cards.filter((card) => card.id !== exclude && word && card.text.includes(word));
      return found.slice(0, 3).map(read);
    },
    start_listening: () => app.missing,
    "plugin:event|listen": ({ event, handler }) => {
      listeners.set(handler, { event, handler });
      return handler;
    },
    reminders_of: () => structuredClone(reminders),
    cancel_reminder: ({ id }) => {
      reminders = reminders.filter((reminder) => reminder.id !== id);
    },
    canvas,
    move_notes: ({ ids, target, x, y }) => {
      const group =
        target === "loose"
          ? null
          : target === "new"
            ? Math.max(...app.cards.map((card) => card.group ?? 0)) + 1
            : target.group;
      ids.forEach((id: number, index: number) => {
        const card = app.cards.find((other) => other.id === id)!;
        Object.assign(card, { group, x: x + 264 * index, y });
      });
      if (group !== null) app.titles[group] ??= "Made by hand";
      app.empty = app.empty.filter((other) => other.id !== group);
      return canvas();
    },
    move_group: ({ id, x, y }) => {
      const members = [
        ...app.cards.filter((card) => card.group === id),
        ...app.empty.filter((other) => other.id === id),
      ];
      members.forEach((member) => Object.assign(member, { x: member.x + x, y: member.y + y }));
      return canvas();
    },
    mark_notes: ({ ids, done }) => {
      app.cards.filter((card) => ids.includes(card.id)).forEach((card) => (card.done = done));
      return canvas();
    },
    delete_notes: ({ ids }) => {
      app.cards = app.cards.filter((card) => !ids.includes(card.id));
      return canvas();
    },
    remove_examples: () => {
      app.cards = app.cards.filter((card) => !app.examples.includes(card.id));
      app.examples = [];
      return canvas();
    },
    list_group: ({ id, listed }) => {
      app.listed = app.listed.filter((other) => other !== id);
      if (listed) app.listed.push(id);
      return canvas();
    },
    delete_group: ({ id, notes }) => {
      app.cards = app.cards.filter((card) => !notes.includes(card.id));
      app.empty = app.empty.filter((other) => other.id !== id);
      return canvas();
    },
    group_text: ({ id }) => {
      const texts = app.cards.filter((card) => card.group === id).map((card) => card.text);
      return [app.titles[id], ...texts].join("\n");
    },
    export_group: () => app.file,
    rename_group: ({ id, title }) => {
      app.titles[id] = title || "Automatic";
      if (!title) app.empty = app.empty.filter((other) => other.id !== id);
      return canvas();
    },
    add_group: ({ title, x, y }) => {
      const id = 90 + app.empty.length;
      app.empty.push({ id, x, y });
      app.titles[id] = title;
      return canvas();
    },
  };
  Object.assign(window, {
    __TAURI_EVENT_PLUGIN_INTERNALS__: {
      unregisterListener: (_: string, id: number) => listeners.delete(id),
    },
    __TAURI_INTERNALS__: {
      transformCallback: (callback: (message: unknown) => void) => callbacks.push(callback) - 1,
      invoke: async (command: string, details: Record<string, unknown>) => {
        if (!command.startsWith("plugin:")) app.calls.push({ command, details });
        if (command === app.failing) throw "The disk is full.";
        return answers[command]?.(details) ?? null;
      },
    },
  });

  // Every frame starts by painting the background, so this is the text of the last one.
  const { fillRect, fillText } = CanvasRenderingContext2D.prototype;
  CanvasRenderingContext2D.prototype.fillRect = function (...area) {
    app.drawn = [];
    fillRect.apply(this, area);
  };
  CanvasRenderingContext2D.prototype.fillText = function (...text) {
    app.drawn.push(text[0]);
    fillText.apply(this, text);
  };
}

type Point = { x: number; y: number };

export class App {
  constructor(readonly page: Page) {}

  get editor() {
    return this.page.getByRole("textbox", { name: "Note", exact: true });
  }

  get canvas() {
    return this.page.locator("canvas");
  }

  get titleBox() {
    return this.page.getByRole("textbox", { name: "Cluster title" });
  }

  async open(setup: Setup = {}) {
    await this.page.addInitScript(pretend, setup);
    await this.page.goto("/");
    await expect(this.editor).toBeFocused();
  }

  get menu() {
    return this.page.getByRole("menu");
  }

  get dialog() {
    return this.page.getByRole("dialog");
  }

  /** Right-clicks, and chooses from the menu when given something to choose. */
  async rightClick({ x, y }: Point, choice?: string) {
    await this.page.mouse.click(x, y, { button: "right" });
    await this.settle();
    if (!choice) return;
    await this.menu.getByRole("menuitem", { name: choice, exact: true }).click();
    await this.settle();
  }

  /** Exactly what the canvas shows, with the mouse away from every note unless it is in use. */
  async picture({ inUse = false } = {}) {
    if (!inUse) await this.page.mouse.move(5, 515);
    await this.settle();
    return this.canvas.evaluate((canvas: HTMLCanvasElement) => canvas.toDataURL());
  }

  /** Opens the canvas, which then shows every note. */
  async openCanvas(setup: Setup = NOTES) {
    await this.open(setup);
    await this.page.keyboard.press("Control+-");
    await expect(this.canvas).toBeFocused();
    await this.settle();
  }

  /** Waits until the canvas has drawn what it was last told. */
  async settle() {
    await this.page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
  }

  /** What the page asked for, for one command. */
  async calls(command: string) {
    const calls = await this.page.evaluate(() => window.app.calls);
    return calls.filter((call) => call.command === command).map((call) => call.details);
  }

  /** Sends the page an event, as the Rust side does. */
  async emit(event: string, payload: unknown = null) {
    await this.page.evaluate(([event, payload]) => window.app.emit(event as string, payload), [
      event,
      payload,
    ]);
  }

  drawn() {
    return this.page.evaluate(() => window.app.drawn);
  }

  async scene() {
    return buildScene(await this.page.evaluate(() => window.app));
  }

  private async view(): Promise<{ scene: Scene; camera: Camera; width: number; height: number }> {
    const { width, height } = this.page.viewportSize()!;
    const scene = await this.scene();
    return { scene, camera: fit(scene.groups, width, height), width, height };
  }

  /** Where a point on the canvas is in the window, while the canvas shows every note. */
  async at(point: Point): Promise<Point> {
    const { camera, width, height } = await this.view();
    return {
      x: (point.x - camera.x) * camera.scale + width / 2,
      y: (point.y - camera.y) * camera.scale + height / 2,
    };
  }

  async card(id: number): Promise<Point> {
    const { scene } = await this.view();
    return this.at(scene.cards.find((card) => card.id === id)!);
  }

  async title(id: number | null): Promise<Point> {
    const { scene } = await this.view();
    const group = scene.groups.find((other: Group) => other.id === id)!;
    const { x, y } = await this.at({ x: (group.left + group.right) / 2, y: group.top - 24 });
    return { x, y: y - 14 };
  }

  async click({ x, y }: Point) {
    await this.page.mouse.click(x, y);
    await this.settle();
  }

  async doubleClick({ x, y }: Point) {
    await this.page.mouse.dblclick(x, y);
    await this.settle();
  }

  async hold(from: Point, to: Point) {
    await this.page.mouse.move(from.x, from.y);
    await this.page.mouse.down();
    await this.page.mouse.move(to.x, to.y, { steps: 8 });
  }

  async drag(from: Point, to: Point) {
    await this.hold(from, to);
    await this.page.mouse.up();
    await this.settle();
  }
}

/** Any error on the page fails the test. */
export const test = base.extend<{ app: App }>({
  app: async ({ page }, use) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(String(error)));
    await use(new App(page));
    expect(errors).toEqual([]);
  },
});
