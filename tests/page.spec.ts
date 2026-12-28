import { expect, test } from "./app";

const card = (id: number, text: string) => ({ id, text, group: null, x: 264 * id, y: 0 });
const cards = [
  card(1, "garden fence quote\nsecond line"),
  card(2, "garden plants"),
  card(3, "dentist"),
];

test.describe("writing", () => {
  test("saves by itself, as one note", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("milk");
    await expect.poll(() => app.calls("save_note")).toEqual([{ id: null, content: "milk" }]);
    await page.keyboard.type(" and eggs");
    const saves = [
      { id: null, content: "milk" },
      { id: 1, content: "milk and eggs" },
    ];
    await expect.poll(() => app.calls("save_note")).toEqual(saves);
  });

  test("Esc saves and hides, and the next page is blank", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("milk");
    await page.keyboard.press("Escape");
    await expect.poll(() => app.calls("hide_window")).toHaveLength(1);
    expect(await app.calls("save_note")).toEqual([{ id: null, content: "milk" }]);
    await expect(app.editor).toHaveValue("");
  });

  test("text stays on the page when saving fails, and is saved later", async ({ app, page }) => {
    await app.open();
    await page.evaluate(() => (window.app.failing = "save_note"));
    await page.keyboard.type("milk");
    await expect(page.locator(".error")).toContainText("your text is still here");
    await page.keyboard.press("Escape");
    await expect(app.editor).toHaveValue("milk");
    expect(await app.calls("hide_window")).toEqual([]);

    await page.evaluate(() => (window.app.failing = null));
    await page.keyboard.type("!");
    await expect.poll(() => page.evaluate(() => window.app.cards.map((note) => note.text))).toEqual(["milk!"]);
    await expect(page.locator(".error")).toHaveCount(0);
  });
});

test.describe("suggestions", () => {
  test("show the first line of related notes, and a click opens one", async ({ app, page }) => {
    await app.open({ cards });
    await page.keyboard.type("new garden");
    const suggestions = page.locator("footer button");
    await expect(suggestions).toHaveText([/^garden fence quoteCtrl\+1$/, /^garden plantsCtrl\+2$/]);
    await suggestions.first().click();
    await expect(app.editor).toHaveValue("garden fence quote\nsecond line");
    // What was being written is kept as a note of its own.
    expect(await app.calls("save_note")).toEqual([{ id: null, content: "new garden" }]);
  });

  test("Ctrl+2 opens the second one", async ({ app, page }) => {
    await app.open({ cards });
    await page.keyboard.type("garden");
    await expect(page.locator("footer button")).toHaveCount(2);
    await page.keyboard.press("Control+2");
    await expect(app.editor).toHaveValue("garden plants");
    await expect(app.editor).toBeFocused();
  });

  test("go away when nothing is related", async ({ app, page }) => {
    await app.open({ cards });
    await page.keyboard.type("garden");
    await expect(page.locator("footer button")).toHaveCount(2);
    await page.keyboard.type(" zebra");
    await expect(page.locator("footer button")).toHaveCount(0);
  });
});

test.describe("moving between notes", () => {
  test("Alt with the arrows steps through them, and past the newest is a blank page", async ({ app, page }) => {
    await app.open({ cards });
    for (const expected of ["dentist", "garden plants", cards[0].text, cards[0].text]) {
      await page.keyboard.press("Alt+ArrowLeft");
      await expect(app.editor).toHaveValue(expected);
    }
    for (const expected of ["garden plants", "dentist", ""]) {
      await page.keyboard.press("Alt+ArrowRight");
      await expect(app.editor).toHaveValue(expected);
    }
  });

  test("Ctrl+N and the button save the note and start another", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("one");
    await page.keyboard.press("Control+n");
    await expect(app.editor).toHaveValue("");
    await page.keyboard.type("two");
    await page.getByRole("button", { name: "New note" }).click();
    await expect(app.editor).toHaveValue("");
    await expect(app.editor).toBeFocused();
    expect(await page.evaluate(() => window.app.cards.map((note) => note.text))).toEqual(["one", "two"]);
  });
});

test.describe("deleting", () => {
  for (const way of ["Ctrl+Z", "the button"]) {
    test(`Ctrl+D deletes a note, and ${way} brings it back`, async ({ app, page }) => {
      await app.open({ cards });
      await page.keyboard.press("Alt+ArrowLeft");
      await expect(app.editor).toHaveValue("dentist");
      await page.keyboard.press("Control+d");
      await expect(app.editor).toHaveValue("");
      expect(await app.calls("delete_note")).toEqual([{ id: 3 }]);
      const undo = page.getByRole("button", { name: /Undo/ });
      await expect(undo).toBeVisible();
      if (way === "the button") await undo.click();
      else await page.keyboard.press("Control+z");
      await expect(app.editor).toHaveValue("dentist");
      expect(await app.calls("restore_note")).toEqual([{ id: 3 }]);
      await expect(undo).toHaveCount(0);
    });
  }

  test("Ctrl+D on a blank page does nothing", async ({ app, page }) => {
    await app.open({ cards });
    await page.keyboard.press("Control+d");
    await app.settle();
    expect(await app.calls("delete_note")).toEqual([]);
  });
});

test("a reminder shows under its note and can be cancelled", async ({ app, page }) => {
  await app.open({ cards, reminders: [{ id: 5, text: "Reminder: Fri 1 Jan, 09:00" }] });
  await page.keyboard.press("Alt+ArrowLeft");
  const reminder = page.locator(".reminder");
  await expect(reminder).toContainText("Fri 1 Jan, 09:00");
  await page.getByRole("button", { name: "Cancel reminder" }).click();
  await expect(reminder).toHaveCount(0);
  expect(await app.calls("cancel_reminder")).toEqual([{ id: 5 }]);
});

test.describe("zoom", () => {
  test("Ctrl with the wheel opens the canvas, and zooming in on a note opens it", async ({ app, page }) => {
    await app.open({ cards: [card(1, "garden plants")] });
    await page.mouse.move(340, 260);
    await page.keyboard.down("Control");
    await page.mouse.wheel(0, 100);
    await page.keyboard.up("Control");
    await expect(app.canvas).toBeVisible();
    await app.settle();
    for (let turn = 0; turn < 20 && (await app.canvas.count()); turn += 1) {
      await page.mouse.wheel(0, -300);
      await app.settle();
    }
    await expect(app.editor).toHaveValue("garden plants");
  });

  test("far out only titles show, and a click on a group goes closer", async ({ app, page }) => {
    const far = Array.from({ length: 12 }, (_, index) => ({
      ...card(index + 1, `note ${index + 1}`),
      group: index < 6 ? 1 : 2,
      x: 264 * (index % 6) + (index < 6 ? 0 : 5280),
    }));
    await app.openCanvas({ cards: far, titles: { 1: "Space", 2: "Tests" } });
    expect(await app.drawn()).toEqual(["Space", "Tests"]);
    await app.click(await app.card(2));
    await expect.poll(() => app.drawn()).toContain("note 2");
    await expect(app.canvas).toBeVisible();
    await page.keyboard.press("0");
    await expect.poll(() => app.drawn()).toEqual(["Space", "Tests"]);
  });
});
