import { expect, NOTES, test, type App } from "./app";

/** What Rust gives someone new: three groups, each a column of three notes. */
const TITLES = ["Trip to Lisbon", "Groceries", "Home repairs"];
const EXAMPLES = {
  cards: TITLES.flatMap((title, group) =>
    [0, 1, 2].map((row) => ({
      id: group * 3 + row + 1,
      text: `${title} ${row + 1}`,
      group: group + 1,
      x: 528 * group,
      y: 184 * row,
    })),
  ),
  titles: Object.fromEntries(TITLES.map((title, group) => [group + 1, title])),
  examples: [1, 2, 3, 4, 5, 6, 7, 8, 9],
};
const NEW = { ...EXAMPLES, start: { welcome: true } };

/** Two groups that are too far apart to read both at once. */
const APART = {
  cards: [
    ...NOTES.cards.slice(0, 3),
    { id: 7, text: "far away", group: 3, x: 7920, y: 0 },
    { id: 8, text: "just as far", group: 3, x: 8184, y: 0 },
    { id: 9, text: "on its own", group: null, x: 4000, y: 3680 },
  ],
  titles: { 1: "Space", 3: "Far" },
};

const allNotes = (app: App) => app.page.getByRole("button", { name: "All notes" });
const back = (app: App) => app.page.getByRole("button", { name: "Back" });
const note = (app: App) => app.page.locator(".said");

test.describe("the way to the canvas", () => {
  test("is always on the page, also without the mouse there", async ({ app, page }) => {
    await app.open(NOTES);
    await page.mouse.move(-5, -5);
    await expect(page.locator(".new")).toHaveCSS("opacity", "0");
    await expect(allNotes(app)).toBeVisible();
    await expect(allNotes(app)).toHaveCSS("opacity", "1");
    await page.keyboard.type("milk");
    await expect(allNotes(app)).toBeVisible();
  });

  test("goes there and back with a click in the same place", async ({ app, page }) => {
    await app.open(NOTES);
    await page.keyboard.type("milk");
    const place = (await allNotes(app).boundingBox())!;
    await page.mouse.click(place.x + 20, place.y + 18);
    await expect(app.canvas).toBeFocused();
    await expect(allNotes(app)).toHaveCount(0);
    await expect(back(app)).toBeVisible();
    await page.mouse.click(place.x + 20, place.y + 18);
    await expect(app.canvas).toHaveCount(0);
    await expect(app.editor).toBeFocused();
    await expect(app.editor).toHaveValue("milk");
  });

  test("fits beside the other buttons in the smallest window", async ({ app, page }) => {
    await page.setViewportSize({ width: 360, height: 260 });
    await app.open();
    const all = (await allNotes(app).boundingBox())!;
    const talk = (await page.getByRole("button", { name: "Talk" }).boundingBox())!;
    expect(all.x + all.width).toBeLessThanOrEqual(talk.x);
    expect(talk.y).toBe(all.y);
  });
});

test("Tab on the canvas never reaches the note behind it", async ({ app, page }) => {
  await app.open({ ...NOTES, start: { note: 6 } });
  await expect(app.editor).toHaveValue("dentist");
  await page.keyboard.press("Control+-");
  await expect(app.canvas).toBeFocused();
  for (const key of ["Tab", "Enter", "x", "Tab", "Enter"]) await page.keyboard.press(key);
  await page.waitForTimeout(400);
  expect(await app.calls("save_note")).toEqual([]);
  await back(app).click();
  await expect(app.editor).toHaveValue("dentist");
});

test.describe("the canvas opens", () => {
  const openNote = async (app: App, id: number) => {
    await app.open({ ...APART, start: { note: id } });
    await expect(app.editor).not.toHaveValue("");
    await allNotes(app).click();
    await app.picture();
  };

  test("on every note when they can all be read", async ({ app, page }) => {
    await app.open({ ...NOTES, cards: NOTES.cards.slice(0, 5), start: { note: 1 } });
    await expect(app.editor).toHaveValue("hello mars");
    await allNotes(app).click();
    await app.picture();
    expect(await app.drawn()).toEqual(expect.arrayContaining(["Space", "Tests", "space", "testing"]));
    await page.keyboard.press("0");
    await app.settle();
    expect(await app.drawn()).toEqual(expect.arrayContaining(["Space", "Tests"]));
  });

  test("on the whole group of the note that was open when there is too much", async ({ app }) => {
    await openNote(app, 1);
    expect((await app.drawn()).sort()).toEqual(["Space", "hello mars", "planets", "space"]);
  });

  test("around a note without a group", async ({ app }) => {
    await openNote(app, 9);
    expect(await app.drawn()).toContain("on its own");
  });

  test("and follows notes that are arranged meanwhile, until the view is moved", async ({ app, page }) => {
    await openNote(app, 1);
    let asked = 1;
    const shift = async () => {
      await page.evaluate(() => {
        window.app.cards.filter((card) => card.group === 1).forEach((card) => (card.y -= 9200));
        window.app.emit("arranged", null);
      });
      asked += 1;
      await expect.poll(() => app.calls("canvas")).toHaveLength(asked);
      await app.settle();
      return app.drawn();
    };
    expect(await shift()).toContain("hello mars");
    await app.drag({ x: 40, y: 480 }, { x: 60, y: 480 });
    // Nothing else pulls the view along either, such as the loose notes.
    expect(await shift()).toEqual([]);
  });
});

test.describe("someone new", () => {
  test("is told what to do until they type", async ({ app, page }) => {
    await app.open(NEW);
    await expect(app.editor).toHaveAttribute("placeholder", /^Just start typing[^]*All notes/);
    expect(await app.calls("page_ready")).toEqual([{ language: "en-US" }]);
    await page.keyboard.type("milk");
    await expect(app.editor).toHaveValue("milk");
    // The text is only a hint, so it is never saved.
    await expect.poll(() => app.calls("save_note")).toEqual([{ id: null, content: "milk" }]);
  });

  test("sees groups at once, and is not told again", async ({ app, page }) => {
    await app.open(NEW);
    await allNotes(app).click();
    await app.picture();
    const texts = EXAMPLES.cards.map((card) => card.text);
    const drawn = (await app.drawn()).join(" ");
    for (const title of TITLES) expect(drawn).toContain(title);
    expect((await app.drawn()).length).toBeGreaterThanOrEqual(texts.length + TITLES.length);
    await expect(note(app)).toContainText("The examples show how your notes get grouped.");
    await page.keyboard.press("Escape");
    await expect(app.editor).not.toHaveAttribute("placeholder");
  });

  test("still sees the groups after writing many notes of their own", async ({ app }) => {
    const mine = [0, 1, 2, 3, 4].map((row) => ({
      id: 20 + row,
      text: `mine ${row}`,
      group: null,
      x: 0,
      y: -552 - 184 * row,
    }));
    await app.open({ ...NEW, cards: [...EXAMPLES.cards, ...mine], start: { welcome: true, note: 24 } });
    await expect(app.editor).toHaveValue("mine 4");
    await allNotes(app).click();
    await app.picture();
    expect(await app.drawn()).toEqual(expect.arrayContaining(TITLES));
  });

  test("removes the examples with one click, and keeps their own notes", async ({ app, page }) => {
    await app.open(NEW);
    await page.keyboard.type("milk");
    await expect.poll(() => app.calls("save_note")).toHaveLength(1);
    await allNotes(app).click();
    await page.getByRole("button", { name: "Remove examples" }).click();
    await expect(page.getByRole("button", { name: "Remove examples" })).toHaveCount(0);
    expect(await app.calls("remove_examples")).toHaveLength(1);
    await expect(app.canvas).toBeFocused();
    // The view goes to what is left, and says how that becomes a group.
    await expect.poll(() => app.drawn()).toContain("milk");
    await expect(note(app)).toContainText("Once three notes are about the same thing");
    await back(app).click();
    await expect(app.editor).toHaveValue("milk");
  });

  test("finds a blank page behind an example that was open", async ({ app, page }) => {
    await app.open(NEW);
    await allNotes(app).click();
    await app.click(await app.card(5));
    await expect(app.editor).toHaveValue("Groceries 2");
    await allNotes(app).click();
    await page.getByRole("button", { name: "Remove examples" }).click();
    await back(app).click();
    await expect(app.editor).toHaveValue("");
    await page.keyboard.type("eggs");
    await expect.poll(() => app.calls("save_note")).toEqual([{ id: null, content: "eggs" }]);
  });

  test("keeps the examples when removing them fails", async ({ app, page }) => {
    await app.open(NEW);
    await page.evaluate(() => (window.app.failing = "remove_examples"));
    await allNotes(app).click();
    await page.getByRole("button", { name: "Remove examples" }).click();
    await expect(page.locator(".error")).toContainText("The disk is full.");
    expect(await page.evaluate(() => window.app.cards.length)).toBe(9);
  });

  test.describe("with Windows in Turkish", () => {
    test.use({ locale: "tr-TR" });

    test("reads all of it in Turkish", async ({ app, page }) => {
      await app.open(NEW);
      expect(await app.calls("page_ready")).toEqual([{ language: "tr-TR" }]);
      await expect(app.editor).toHaveAttribute("placeholder", /^Yazmaya başlayın[^]*Tüm notlar/);
      await page.getByRole("button", { name: "Tüm notlar" }).click();
      await expect(note(app)).toContainText("Örnekler, notlarınızın nasıl gruplandığını gösterir.");
      await page.getByRole("button", { name: "Örnekleri kaldır" }).click();
      await expect(note(app)).toContainText("Aynı konuda üç not olunca");
      await page.getByRole("button", { name: "Geri" }).click();
      await expect(app.editor).toBeFocused();
    });
  });
});

test.describe("someone who knows the app", () => {
  test("gets a blank page without any text", async ({ app }) => {
    await app.open(NOTES);
    await expect(app.editor).not.toHaveAttribute("placeholder");
  });

  test("sees no line under groups of their own", async ({ app }) => {
    await app.openCanvas();
    await expect(note(app)).toHaveCount(0);
  });

  test("sees how to get a group while there is none", async ({ app }) => {
    await app.openCanvas({ cards: NOTES.cards.slice(5) });
    await expect(note(app)).toContainText("Once three notes are about the same thing");
  });
});
