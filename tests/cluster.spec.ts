import { expect, NOTES, test, type App } from "./app";

const BLANK = { x: 900, y: 700 };
/** One group, close enough to read its notes. */
const NEAR = { cards: NOTES.cards.slice(0, 3), titles: { 1: "Space" } };
/** Two groups far apart, so that notes are plain shapes. */
const FAR = {
  ...NOTES,
  cards: [...NOTES.cards, { id: 7, text: "far", group: null, x: 0, y: 2300 }],
};
const ALL = ["Show as list", "Copy all notes", "Export…", "Delete cluster…"];

const items = (app: App) => app.menu.getByRole("menuitem");

test.describe("the menu of a cluster", () => {
  for (const [name, spot] of [
    ["its title", (app: App) => app.title(1)],
    ["the space between its notes", (app: App) => app.at({ x: 132, y: 0 })],
    ["the edge around its notes", (app: App) => app.at({ x: 0, y: -90 })],
  ] as const) {
    test(`opens on ${name}, shows which cluster, and does nothing yet`, async ({ app }) => {
      await app.openCanvas(NEAR);
      const before = await app.picture();
      await app.rightClick(await spot(app));
      await expect(items(app)).toHaveText(ALL);
      await expect(items(app).first()).toBeFocused();
      expect(await app.picture()).not.toBe(before);
      await app.page.keyboard.press("Escape");
      await expect(app.menu).toHaveCount(0);
      await expect(app.canvas).toBeFocused();
      expect(await app.picture()).toBe(before);
      const commands = await app.page.evaluate(() => window.app.calls.map((call) => call.command));
      for (const command of ["list_group", "group_text", "export_group", "delete_group"]) {
        expect(commands).not.toContain(command);
      }
      await expect(app.titleBox).toHaveCount(0);
    });
  }

  test("stays inside the window", async ({ app, page }) => {
    await app.openCanvas(NEAR);
    const from = await app.title(1);
    await app.drag({ x: 640, y: 60 }, { x: 640, y: 60 + 500 - from.y });
    await app.rightClick({ x: from.x, y: 505 });
    await expect(app.menu).toBeVisible();
    const box = (await app.menu.boundingBox())!;
    expect(box.y + box.height).toBeLessThanOrEqual(520);
    expect(page.viewportSize()!.height).toBe(520);
  });

  test("a note still has a menu of its own", async ({ app }) => {
    await app.openCanvas(NEAR);
    await app.rightClick(await app.card(2));
    await expect(items(app).first()).toHaveText("Mark as done");
  });

  for (const [name, spot] of [
    ["the title of the loose notes", (app: App) => app.title(null)],
    ["an empty space", (app: App) => app.at(BLANK)],
  ] as const) {
    test(`does not open on ${name}`, async ({ app }) => {
      await app.openCanvas();
      await app.rightClick(await spot(app));
      await expect(app.menu).toHaveCount(0);
    });
  }

  test("works with the keyboard", async ({ app, page }) => {
    await app.openCanvas();
    await app.rightClick(await app.title(1));
    await page.keyboard.press("ArrowUp");
    await expect(items(app).last()).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    expect(await app.calls("list_group")).toEqual([{ id: 1, listed: true }]);
    await expect(app.canvas).toBeFocused();
  });

  test("a cluster without notes can only be deleted", async ({ app }) => {
    await app.openCanvas({ ...NOTES, titles: { ...NOTES.titles, 9: "Ideas" }, empty: [{ id: 9, x: 528, y: 920 }] });
    await app.rightClick(await app.title(9));
    await expect(items(app)).toHaveText(["Delete cluster…"]);
    await items(app).click();
    await expect(app.dialog).toContainText("It has no notes inside it.");
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    expect(await app.calls("delete_group")).toEqual([{ id: 9, notes: [] }]);
    await app.settle();
    expect(await app.drawn()).not.toContain("Ideas");
  });
});

test.describe("a cluster as a list", () => {
  test("can be turned on and off, for one cluster", async ({ app }) => {
    await app.openCanvas();
    const before = await app.picture();
    const places = await app.page.evaluate(() => structuredClone(window.app.cards));
    await app.rightClick(await app.title(1), "Show as list");
    expect(await app.calls("list_group")).toEqual([{ id: 1, listed: true }]);
    expect(await app.picture()).not.toBe(before);
    const { groups } = await app.scene();
    expect(groups.filter((group) => group.listed).map((group) => group.id)).toEqual([1]);
    await app.page.keyboard.press("0");
    await app.page.waitForTimeout(350);
    await app.rightClick(await app.title(1), "Show as cards");
    expect((await app.calls("list_group"))[1]).toEqual({ id: 1, listed: false });
    await app.page.keyboard.press("0");
    await app.page.waitForTimeout(350);
    expect(await app.picture()).toBe(before);
    // No note got another place along the way.
    expect(await app.page.evaluate(() => window.app.cards)).toEqual(places);
  });

  test("has one line for each note, cut off when it is long", async ({ app }) => {
    const long = "a long note about planets ".repeat(8).trim();
    const texts = ["groceries\n☐ milk\n☑ bread", long, "short"];
    const cards = texts.map((text, index) => ({ id: index + 1, text, group: 1, x: 264 * index, y: 0 }));
    await app.openCanvas({ cards, titles: { 1: "Mix" }, listed: [1] });
    const drawn = await app.drawn();
    expect(drawn).toContain("groceries ☐ milk ☑ bread");
    expect(drawn).toContain("short");
    const cut = drawn.filter((text) => text.startsWith("a long note"));
    expect(cut).toHaveLength(1);
    expect(cut[0]).toMatch(/^a long note about planets a .*…$/);
    expect(long.startsWith(cut[0].slice(0, -1))).toBe(true);
    // The lines are below each other, in the order they were written.
    const { cards: rows } = await app.scene();
    expect(new Set(rows.map((row) => row.x)).size).toBe(1);
    expect(rows.map((row) => row.y - rows[0].y)).toEqual([0, 36, 72]);
  });

  test("a click on a line opens that note", async ({ app }) => {
    await app.openCanvas({ ...NEAR, listed: [1] });
    await app.click(await app.card(2));
    await expect(app.editor).toHaveValue("planets");
  });

  test("lines have the menu of a note", async ({ app }) => {
    await app.openCanvas({ ...NEAR, listed: [1] });
    const before = await app.picture();
    await app.rightClick(await app.card(3), "Mark as done");
    expect(await app.calls("mark_notes")).toEqual([{ ids: [3], done: true }]);
    expect(await app.picture()).not.toBe(before);
    await app.rightClick(await app.card(3), "Delete note…");
    await expect(app.dialog.locator(".text")).toHaveText("space");
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    expect(await app.calls("delete_notes")).toEqual([{ ids: [3] }]);
  });

  test("a line can be dragged to another cluster, and lands at the pointer", async ({ app }) => {
    await app.openCanvas({ ...NOTES, listed: [1] });
    const { x, y } = await app.card(2);
    // From the far end of the line.
    const start = await app.at({ x: 0, y: 0 });
    const end = await app.at({ x: 200, y: 0 });
    await app.drag({ x: x + end.x - start.x, y }, await app.card(5));
    const [move] = await app.calls("move_notes");
    expect(move).toMatchObject({ ids: [2], target: { group: 2 } });
    expect(Math.abs((move.x as number) - 1320)).toBeLessThan(10);
    expect(Math.abs(move.y as number)).toBeLessThan(10);
  });

  test("notes can be dropped on a list, and a line back in its own list stays", async ({ app }) => {
    await app.openCanvas({ ...NOTES, listed: [1] });
    await app.drag(await app.card(1), await app.card(3));
    expect(await app.calls("move_notes")).toEqual([]);
    await app.drag(await app.card(4), await app.card(3));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [4], target: { group: 1 } }]);
  });

  test("lines can be picked with Ctrl+click and with a box", async ({ app, page }) => {
    await app.openCanvas({ ...NEAR, listed: [1] });
    await page.keyboard.down("Control");
    for (const id of [1, 3]) await app.click(await app.card(id));
    await page.keyboard.up("Control");
    await app.rightClick(await app.card(3), "Mark 2 notes as done");
    expect(await app.calls("mark_notes")).toEqual([{ ids: [1, 3], done: true }]);
    await page.keyboard.down("Shift");
    const [first, second] = [await app.card(1), await app.card(2)];
    await app.drag({ x: 20, y: first.y }, { x: 340, y: second.y });
    await page.keyboard.up("Shift");
    await app.rightClick(await app.card(1), "Delete 2 notes…");
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    expect(await app.calls("delete_notes")).toEqual([{ ids: [1, 2] }]);
  });

  test("it can be renamed and moved like any cluster", async ({ app, page }) => {
    await app.openCanvas({ ...NOTES, listed: [1] });
    await app.click(await app.title(1));
    await page.keyboard.type("Sky");
    await page.keyboard.press("Enter");
    expect(await app.calls("rename_group")).toEqual([{ id: 1, title: "Sky" }]);
    await app.settle();
    const from = await app.title(1);
    await app.drag(from, { x: from.x + 40, y: from.y + 80 });
    expect(await app.calls("move_group")).toMatchObject([{ id: 1 }]);
    expect((await app.scene()).groups.find((group) => group.id === 1)!.listed).toBe(true);
  });

  test("from far away, its lines are too small to pick, so the menu is the cluster's", async ({ app }) => {
    await app.openCanvas({ ...FAR, listed: [1] });
    await app.rightClick(await app.card(2));
    await expect(items(app).first()).toHaveText("Show as cards");
    await app.page.keyboard.press("Escape");
    // On cards, it is still the note's.
    await app.rightClick(await app.card(4));
    await expect(items(app).first()).toHaveText("Mark as done");
  });

  test("the list comes into sight when its cards were further down", async ({ app, page }) => {
    const cards = Array.from({ length: 40 }, (_, index) => ({
      id: index + 1, text: `note ${index}`, group: 1, x: 264 * (index % 2), y: 184 * Math.floor(index / 2),
    }));
    await app.openCanvas({ cards, titles: { 1: "Tall" } });
    const { x, y } = await app.card(39);
    await page.mouse.move(x, y);
    // Close enough to see only the last few notes, and the space between them.
    for (let step = 0; step < 6; step += 1) await page.mouse.wheel(0, -120);
    await app.settle();
    expect(await app.drawn()).not.toContain("note 0");
    await app.rightClick({ x: 300, y: 80 });
    await items(app).first().click();
    await page.waitForTimeout(400);
    expect(await app.calls("list_group")).toHaveLength(1);
    expect(await app.drawn()).toEqual(expect.arrayContaining(["note 0", "Tall"]));
  });

  test("a failure says so", async ({ app, page }) => {
    await app.openCanvas();
    await page.evaluate(() => (window.app.failing = "list_group"));
    await app.rightClick(await app.title(1), "Show as list");
    await expect(page.locator(".error")).toContainText("The disk is full.");
  });
});

test.describe("copying and exporting a cluster", () => {
  test("Copy all notes puts them on the clipboard and says so", async ({ app, context, page }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await app.openCanvas();
    await app.rightClick(await app.title(1), "Copy all notes");
    const said = page.locator(".said");
    await expect(said).toHaveText("All notes copied");
    expect(await app.calls("group_text")).toEqual([{ id: 1 }]);
    const copied = await page.evaluate(() => navigator.clipboard.readText());
    expect(copied.split(/\r?\n/)).toEqual(["Space", "hello mars", "planets", "space"]);
    await expect(app.canvas).toBeFocused();
    await expect(said).toHaveCount(0, { timeout: 5000 });
  });

  test("Export says which file it saved", async ({ app, page }) => {
    await app.openCanvas();
    await page.evaluate(() => (window.app.file = "Tests.docx"));
    await app.rightClick(await app.title(2), "Export…");
    await expect(page.locator(".said")).toHaveText("Saved as Tests.docx");
    expect(await app.calls("export_group")).toEqual([{ id: 2 }]);
    await expect(app.canvas).toBeVisible();
  });

  test("closing the dialog without a file says nothing", async ({ app, page }) => {
    await app.openCanvas();
    await app.rightClick(await app.title(2), "Export…");
    expect(await app.calls("export_group")).toHaveLength(1);
    await expect(page.locator(".said")).toHaveCount(0);
    await expect(app.canvas).toBeFocused();
  });

  test("a file that can't be saved is explained", async ({ app, page }) => {
    await app.openCanvas();
    await page.evaluate(() => (window.app.failing = "export_group"));
    await app.rightClick(await app.title(2), "Export…");
    await expect(page.locator(".error")).toContainText("The disk is full.");
  });
});

test.describe("deleting a cluster", () => {
  const WARNING = "The cluster and all 3 notes inside it will be lost forever.";

  test("warns that the cluster and all of its notes are lost forever", async ({ app }) => {
    await app.openCanvas();
    await app.rightClick(await app.title(1), "Delete cluster…");
    await expect(app.menu).toHaveCount(0);
    await expect(app.dialog.locator(".text")).toHaveText("Space");
    await expect(app.dialog.locator(".warning")).toHaveText(WARNING);
    await expect(app.dialog.getByRole("button")).toHaveText(["Cancel", "Delete everything"]);
    // A stray Enter must not delete anything.
    await expect(app.dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    expect(await app.calls("delete_group")).toEqual([]);
  });

  test("Delete everything removes its notes and nothing else", async ({ app }) => {
    await app.openCanvas();
    await app.rightClick(await app.title(1), "Delete cluster…");
    await app.dialog.getByRole("button", { name: "Delete everything" }).click();
    expect(await app.calls("delete_group")).toEqual([{ id: 1, notes: [1, 2, 3] }]);
    await app.settle();
    const drawn = await app.drawn();
    expect(drawn).not.toContain("Space");
    expect(drawn).toEqual(expect.arrayContaining(["Tests", "Loose notes"]));
    await expect(app.canvas).toBeFocused();
  });

  for (const key of ["Escape", "Enter"]) {
    test(`${key} keeps everything`, async ({ app, page }) => {
      await app.openCanvas();
      const before = await app.picture();
      await app.rightClick(await app.title(1), "Delete cluster…");
      await page.keyboard.press(key);
      await expect(app.dialog).toHaveCount(0);
      expect(await app.calls("delete_group")).toEqual([]);
      expect(await app.picture()).toBe(before);
    });
  }

  test("one note is not called all notes", async ({ app }) => {
    await app.openCanvas({ cards: [NOTES.cards[0]], titles: NOTES.titles });
    await app.rightClick(await app.title(1), "Delete cluster…");
    await expect(app.dialog).toContainText("The cluster and the note inside it will be lost forever.");
  });

  test("works from a list, and leaves picked notes of other clusters", async ({ app, page }) => {
    await app.openCanvas({ ...NOTES, listed: [1] });
    await page.keyboard.down("Control");
    await app.click(await app.card(5));
    await page.keyboard.up("Control");
    await app.rightClick(await app.title(1), "Delete cluster…");
    await expect(app.dialog.locator(".warning")).toHaveText(WARNING);
    await app.dialog.getByRole("button", { name: "Delete everything" }).click();
    expect(await app.calls("delete_group")).toEqual([{ id: 1, notes: [1, 2, 3] }]);
    expect(await app.calls("delete_notes")).toEqual([]);
  });

  test("a note that joined after the warning is not deleted with it", async ({ app, page }) => {
    await app.openCanvas();
    await app.rightClick(await app.title(1), "Delete cluster…");
    await page.evaluate(() => {
      window.app.cards.find((card) => card.id === 6)!.group = 1;
      window.app.emit("arranged", null);
    });
    await app.settle();
    await expect(app.dialog.locator(".warning")).toHaveText(WARNING);
    await app.dialog.getByRole("button", { name: "Delete everything" }).click();
    expect(await app.calls("delete_group")).toEqual([{ id: 1, notes: [1, 2, 3] }]);
  });

  test("the note that was open leaves a blank page behind", async ({ app, page }) => {
    await app.open({ ...NOTES, start: { note: 3 } });
    await expect(app.editor).toHaveValue("space");
    await page.keyboard.press("Control+-");
    await expect(app.canvas).toBeFocused();
    await page.keyboard.press("0");
    await app.settle();
    await app.rightClick(await app.title(1), "Delete cluster…");
    await app.dialog.getByRole("button", { name: "Delete everything" }).click();
    await app.settle();
    await page.keyboard.press("Escape");
    await expect(app.editor).toHaveValue("");
    await page.keyboard.type("new");
    await expect.poll(() => app.calls("save_note")).toEqual([{ id: null, content: "new" }]);
  });

  test("a failure says so, and the notes are still there", async ({ app, page }) => {
    await app.openCanvas();
    await page.evaluate(() => (window.app.failing = "delete_group"));
    await app.rightClick(await app.title(1), "Delete cluster…");
    await app.dialog.getByRole("button", { name: "Delete everything" }).click();
    await expect(page.locator(".error")).toContainText("The disk is full.");
    expect(await page.evaluate(() => window.app.cards.length)).toBe(6);
  });
});
