import { expect, NOTES, test } from "./app";

const BLANK = { x: 900, y: 700 };
/** Two groups far apart, so that notes are plain shapes. */
const FAR = {
  ...NOTES,
  cards: [...NOTES.cards, { id: 7, text: "far", group: null, x: 0, y: 2300 }],
};
/** One group, close enough to read its notes and to open one with a click. */
const NEAR = { cards: NOTES.cards.slice(0, 3), titles: { 1: "Space" } };

test.describe("the menu of a note", () => {
  test("opens where the note is right-clicked, and does nothing yet", async ({ app }) => {
    await app.openCanvas();
    const before = await app.picture();
    const spot = await app.card(1);
    await app.rightClick(spot);
    await expect(app.menu.getByRole("menuitem")).toHaveText(["Mark as done", "Delete note…"]);
    await expect(app.menu.getByRole("menuitem").first()).toBeFocused();
    const box = (await app.menu.boundingBox())!;
    expect(Math.abs(box.x - spot.x)).toBeLessThan(3);
    expect(Math.abs(box.y - spot.y)).toBeLessThan(3);
    // The note it is about has a frame.
    expect(await app.picture()).not.toBe(before);
    expect(await app.calls("mark_notes")).toEqual([]);
    expect(await app.calls("delete_notes")).toEqual([]);
  });

  test("stays inside the window", async ({ app, page }) => {
    await app.openCanvas();
    // Brings the last note to the bottom right corner.
    const from = await app.card(5);
    const by = { x: 660 - from.x, y: 505 - from.y };
    const blank = { x: 340, y: 10 + from.y + 60 };
    await app.drag(blank, { x: blank.x + by.x, y: blank.y + by.y });
    await page.mouse.click(660, 505, { button: "right" });
    await expect(app.menu).toBeVisible();
    const box = (await app.menu.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(680);
    expect(box.y + box.height).toBeLessThanOrEqual(520);
  });

  for (const [name, spot] of [
    ["an empty space", BLANK],
    ["the space between two notes", { x: 132, y: 0 }],
  ] as const) {
    test(`does not open on ${name}`, async ({ app }) => {
      await app.openCanvas(name === "an empty space" ? NOTES : NEAR);
      await app.rightClick(await app.at(spot));
      await expect(app.menu).toHaveCount(0);
    });
  }

  test("opens on notes that are too small to drag, and shows which one", async ({ app }) => {
    const farther = { ...FAR.cards[6], y: 4600 };
    await app.openCanvas({ ...FAR, cards: [...NOTES.cards, farther] });
    const before = await app.picture();
    await app.rightClick(await app.card(5));
    expect(await app.picture()).not.toBe(before);
    await app.menu.getByRole("menuitem", { name: "Mark as done" }).click();
    expect(await app.calls("mark_notes")).toEqual([{ ids: [5], done: true }]);
    await app.drag(await app.card(5), await app.card(1));
    expect(await app.calls("move_notes")).toEqual([]);
  });

  test("does not open on a title", async ({ app }) => {
    await app.openCanvas();
    await app.rightClick(await app.title(1));
    await expect(app.menu).toHaveCount(0);
    await expect(app.titleBox).toHaveCount(0);
  });

  test("the browser's own menu never opens", async ({ app, page }) => {
    await app.openCanvas();
    await page.evaluate(() => {
      window.addEventListener("contextmenu", (event) => {
        document.title = event.defaultPrevented ? "prevented" : "opened";
      });
    });
    for (const spot of [BLANK, { x: 0, y: 0 }]) {
      await page.evaluate(() => (document.title = ""));
      await app.rightClick(await app.at(spot));
      expect(await page.title()).toBe("prevented");
    }
    await page.evaluate(() => (document.title = ""));
    await app.menu.click({ button: "right" });
    expect(await page.title()).toBe("prevented");
  });

  test("Esc closes only the menu", async ({ app, page }) => {
    await app.openCanvas();
    const before = await app.picture();
    await app.rightClick(await app.card(1));
    await page.keyboard.press("Escape");
    await expect(app.menu).toHaveCount(0);
    await expect(app.canvas).toBeFocused();
    expect(await app.picture()).toBe(before);
    await page.keyboard.press("Escape");
    await expect(app.canvas).toHaveCount(0);
  });

  test("a click beside it only closes it", async ({ app }) => {
    await app.openCanvas(NEAR);
    await app.rightClick(await app.card(3));
    await app.click(await app.card(2));
    await expect(app.menu).toHaveCount(0);
    // The note under that click did not open, but the next click does that.
    await expect(app.canvas).toBeVisible();
    await app.click(await app.card(2));
    await expect(app.editor).toHaveValue("planets");
  });

  test("zooming closes it", async ({ app, page }) => {
    await app.openCanvas();
    await app.rightClick(await app.card(1));
    const { x, y } = await app.at(BLANK);
    await page.mouse.move(x, y);
    await page.mouse.wheel(0, 100);
    await expect(app.menu).toHaveCount(0);
  });

  test("a right-click on another note moves it there", async ({ app }) => {
    await app.openCanvas();
    await app.rightClick(await app.card(1));
    await app.rightClick(await app.card(4), "Mark as done");
    expect(await app.calls("mark_notes")).toEqual([{ ids: [4], done: true }]);
  });

  test("works with the keyboard", async ({ app, page }) => {
    await app.openCanvas();
    await app.rightClick(await app.card(1));
    const items = app.menu.getByRole("menuitem");
    await page.keyboard.press("ArrowDown");
    await expect(items.nth(1)).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(items.nth(0)).toBeFocused();
    await page.keyboard.press("ArrowUp");
    await expect(items.nth(1)).toBeFocused();
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("Enter");
    expect(await app.calls("mark_notes")).toEqual([{ ids: [1], done: true }]);
    await expect(app.canvas).toBeFocused();
  });

  test("a right-click in the middle of a drag is ignored", async ({ app, page }) => {
    await app.openCanvas();
    const to = await app.card(5);
    await app.hold(await app.card(3), to);
    await page.mouse.click(to.x, to.y, { button: "right" });
    await expect(app.menu).toHaveCount(0);
    await page.mouse.up();
    await app.settle();
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [3], target: { group: 2 } }]);
  });
});

test.describe("marking a note as done", () => {
  for (const [name, setup] of [
    ["while its text can be read", NEAR],
    ["from far away", FAR],
  ] as const) {
    test(`shows, and can be undone, ${name}`, async ({ app }) => {
      await app.openCanvas(setup);
      const before = await app.picture();
      const drawn = await app.drawn();
      await app.rightClick(await app.card(1), "Mark as done");
      await expect(app.menu).toHaveCount(0);
      expect(await app.calls("mark_notes")).toEqual([{ ids: [1], done: true }]);
      expect(await app.picture()).not.toBe(before);
      // It keeps its text and its place.
      expect(await app.drawn()).toEqual(drawn);
      await app.rightClick(await app.card(1));
      await expect(app.menu.getByRole("menuitem").first()).toHaveText("Mark as not done");
      await app.menu.getByRole("menuitem").first().click();
      expect(await app.calls("mark_notes")).toHaveLength(2);
      expect((await app.calls("mark_notes"))[1]).toEqual({ ids: [1], done: false });
      expect(await app.picture()).toBe(before);
    });
  }

  test("looks faded, with a line through each line of text", async ({ app }) => {
    const text = "the first line\nthe second line";
    const side = (done: boolean, x: number) => ({ id: x + 1, text, group: null, x, y: 0, done });
    await app.openCanvas({ cards: [side(false, 0), side(true, 528)] });
    const looks = await app.canvas.evaluate((canvas: HTMLCanvasElement) => {
      const { height, width } = canvas;
      const { data } = canvas.getContext("2d")!.getImageData(0, 0, width, height);
      const dark = (x: number, y: number) => 255 - data[4 * (y * width + x)];
      return [0, width / 2].map((left) => {
        let darkest = 0;
        let lines = 0;
        for (let y = 0; y < height; y += 1) {
          let run = 0;
          let longest = 0;
          for (let x = left; x < left + width / 2; x += 1) {
            darkest = Math.max(darkest, dark(x, y));
            // The line may fall between two rows of pixels, which makes both of them paler.
            run = dark(x, y) > 45 ? run + 1 : 0;
            longest = Math.max(longest, run);
          }
          if (longest > 40) lines += 1;
        }
        return { darkest, lines };
      });
    });
    const [plain, done] = looks;
    expect(done.darkest).toBeLessThan(plain.darkest - 50);
    expect(plain.lines).toBe(0);
    expect(done.lines).toBeGreaterThanOrEqual(2);
  });

  test("it still opens, and can be moved", async ({ app }) => {
    const cards = NEAR.cards.map((card) => ({ ...card, done: true }));
    await app.openCanvas({ ...NEAR, cards });
    await app.drag(await app.card(3), await app.at({ x: 700, y: 184 }));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [3], target: "new" }]);
    await app.page.keyboard.press("0");
    await app.settle();
    await app.click(await app.card(2));
    await expect(app.editor).toHaveValue("planets");
  });

  test("several at once, picked with Ctrl+click", async ({ app, page }) => {
    await app.openCanvas({
      ...NOTES,
      cards: NOTES.cards.map((card) => ({ ...card, done: card.id === 4 })),
    });
    const pick = async () => {
      await page.keyboard.down("Control");
      for (const id of [1, 4]) await app.click(await app.card(id));
      await page.keyboard.up("Control");
    };
    await pick();
    // One of them was done before, so this makes them alike.
    await app.rightClick(await app.card(4), "Mark 2 notes as done");
    // That let go of them.
    await app.rightClick(await app.card(4), "Mark as not done");
    await app.rightClick(await app.card(4), "Mark as done");
    await pick();
    await app.rightClick(await app.card(1), "Mark 2 notes as not done");
    expect(await app.calls("mark_notes")).toEqual([
      { ids: [1, 4], done: true },
      { ids: [4], done: false },
      { ids: [4], done: true },
      { ids: [1, 4], done: false },
    ]);
  });

  test("a note that is not one of the picked ones is marked alone", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Control");
    for (const id of [1, 2]) await app.click(await app.card(id));
    await page.keyboard.up("Control");
    await app.rightClick(await app.card(5), "Mark as done");
    expect(await app.calls("mark_notes")).toEqual([{ ids: [5], done: true }]);
  });

  test("a failure says so and changes nothing", async ({ app, page }) => {
    await app.openCanvas();
    await page.evaluate(() => (window.app.failing = "mark_notes"));
    await app.rightClick(await app.card(1), "Mark as done");
    await expect(page.locator(".error")).toContainText("The disk is full.");
    expect(await page.evaluate(() => window.app.cards.some((card) => card.done))).toBe(false);
  });
});

test.describe("deleting a note", () => {
  test("asks first, and shows which note it is", async ({ app }) => {
    await app.openCanvas();
    await app.rightClick(await app.card(3), "Delete note…");
    await expect(app.menu).toHaveCount(0);
    await expect(app.dialog).toContainText("Delete this note?");
    await expect(app.dialog.locator(".text")).toHaveText("space");
    await expect(app.dialog).toContainText("This can’t be undone.");
    await expect(app.dialog.getByRole("button")).toHaveText(["Cancel", "Delete"]);
    // A stray Enter must not delete anything.
    await expect(app.dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    expect(await app.calls("delete_notes")).toEqual([]);
  });

  test("Delete removes it, and only it", async ({ app }) => {
    await app.openCanvas();
    await app.rightClick(await app.card(3), "Delete note…");
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    await expect(app.dialog).toHaveCount(0);
    expect(await app.calls("delete_notes")).toEqual([{ ids: [3] }]);
    await app.settle();
    expect(await app.drawn()).toEqual(expect.arrayContaining(["Space", "Tests", "Loose notes"]));
    await expect(app.canvas).toBeFocused();
    await app.rightClick(await app.at({ x: 0, y: 184 }));
    await expect(app.menu).toHaveCount(0);
  });

  for (const [name, leave] of [
    ["Cancel", (page) => page.getByRole("button", { name: "Cancel" }).click()],
    ["Esc", (page) => page.keyboard.press("Escape")],
    ["Enter", (page) => page.keyboard.press("Enter")],
    // Leaves the buttons first, so that none of them has the keyboard.
    ["a click on the text and Esc", async (page) => {
      await page.locator(".confirm .text").click();
      await page.keyboard.press("Escape");
    }],
  ] as [string, (page: import("@playwright/test").Page) => Promise<void>][]) {
    test(`${name} keeps it, and stays on the canvas`, async ({ app, page }) => {
      await app.openCanvas();
      const before = await app.picture();
      await app.rightClick(await app.card(3), "Delete note…");
      await leave(page);
      await expect(app.dialog).toHaveCount(0);
      await expect(app.canvas).toBeFocused();
      expect(await app.calls("delete_notes")).toEqual([]);
      expect(await app.picture()).toBe(before);
    });
  }

  test("a click beside the box does nothing", async ({ app, page }) => {
    await app.openCanvas();
    await app.rightClick(await app.card(3), "Delete note…");
    await page.mouse.click(20, 500);
    await expect(app.dialog).toBeVisible();
    await expect(app.canvas).toBeVisible();
    expect(await app.calls("delete_notes")).toEqual([]);
  });

  test("a long note is cut short in the box", async ({ app, page }) => {
    const text = `${"https://example.com/".repeat(8)}\n${"many words ".repeat(20)}`.slice(0, 240);
    await app.openCanvas({ cards: [{ id: 1, text, group: null, x: 0, y: 0 }] });
    await app.rightClick(await app.card(1), "Delete note…");
    const box = (await app.dialog.boundingBox())!;
    expect(box.width).toBeLessThanOrEqual(340);
    expect(box.height).toBeLessThan(260);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(680);
  });

  test("several at once, picked with a box", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Shift");
    await app.drag(await app.at({ x: 500, y: 330 }), await app.at({ x: -160, y: -100 }));
    await page.keyboard.up("Shift");
    await app.rightClick(await app.card(2), "Delete 3 notes…");
    await expect(app.dialog).toContainText("Delete 3 notes?");
    await expect(app.dialog.locator(".text")).toHaveCount(0);
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    expect(await app.calls("delete_notes")).toEqual([{ ids: [1, 2, 3] }]);
    await app.settle();
    expect(await app.drawn()).not.toContain("Space");
  });

  test("Esc in the box keeps what was picked", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Control");
    for (const id of [1, 2]) await app.click(await app.card(id));
    await page.keyboard.up("Control");
    await app.rightClick(await app.card(1), "Delete 2 notes…");
    await page.keyboard.press("Escape");
    await app.rightClick(await app.card(2));
    await expect(app.menu.getByRole("menuitem").first()).toHaveText("Mark 2 notes as done");
  });

  test("the note that was open leaves a blank page behind", async ({ app, page }) => {
    await app.open({ ...NOTES, start: { note: 3 } });
    await expect(app.editor).toHaveValue("space");
    await page.keyboard.press("Control+-");
    await expect(app.canvas).toBeFocused();
    await page.keyboard.press("0");
    await app.settle();
    await app.rightClick(await app.card(3), "Delete note…");
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    await app.settle();
    await page.keyboard.press("Escape");
    await expect(app.editor).toBeFocused();
    await expect(app.editor).toHaveValue("");
    // What is written next is a note of its own, and the old one stays deleted.
    await page.keyboard.type("new");
    await expect.poll(() => app.calls("save_note")).toEqual([{ id: null, content: "new" }]);
  });

  test("another note stays open, without the deleted one among its matches", async ({ app, page }) => {
    const cards = [NOTES.cards[3], NOTES.cards[4]].map((card, index) => ({ ...card, id: index + 1 }));
    await app.open({ ...NOTES, cards });
    await page.keyboard.type("my test");
    await expect(page.locator("footer button")).toHaveCount(2);
    await page.keyboard.press("Control+-");
    await expect(app.canvas).toBeFocused();
    await page.keyboard.press("0");
    await app.settle();
    await app.rightClick(await app.card(1), "Delete note…");
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    await app.settle();
    await page.keyboard.press("Escape");
    await expect(app.editor).toHaveValue("my test");
    await expect(page.locator("footer")).not.toContainText("test note");
  });

  test("words still on their way don't bring it back", async ({ app, page }) => {
    await app.open({ ...NOTES, start: { note: 3 } });
    await expect(app.editor).toHaveValue("space");
    await page.keyboard.press("Control+m");
    const [{ session }] = await app.calls("start_listening");
    await app.emit("voice", { kind: "listening", session });
    await page.keyboard.press("Control+-");
    await expect(app.canvas).toBeFocused();
    await page.keyboard.press("0");
    await app.settle();
    await app.rightClick(await app.card(3), "Delete note…");
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    await app.settle();
    await app.emit("voice", { kind: "words", session, text: " and stars" });
    await app.emit("voice", { kind: "ended", session, problem: null });
    await page.waitForTimeout(500);
    expect(await app.calls("save_note")).toEqual([]);
    await page.keyboard.press("Escape");
    await expect(app.editor).toHaveValue("");
  });

  test("a failure says so, and the note is still there", async ({ app, page }) => {
    await app.open({ ...NOTES, start: { note: 3 } });
    await expect(app.editor).toHaveValue("space");
    await page.keyboard.press("Control+-");
    await expect(app.canvas).toBeFocused();
    await page.keyboard.press("0");
    await app.settle();
    await page.evaluate(() => (window.app.failing = "delete_notes"));
    await app.rightClick(await app.card(3), "Delete note…");
    await app.dialog.getByRole("button", { name: "Delete" }).click();
    await expect(page.locator(".error")).toContainText("The disk is full.");
    await expect(app.editor).toHaveValue("space");
  });
});
