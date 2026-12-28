import { expect, NOTES, test } from "./app";

/** An empty spot, away from every note. */
const BLANK = { x: 900, y: 700 };

test("shows every group with its title", async ({ app }) => {
  await app.openCanvas();
  expect(await app.drawn()).toEqual(expect.arrayContaining(["Space", "Tests", "Loose notes"]));
});

test.describe("renaming a group", () => {
  test("click the title, type and press Enter", async ({ app, page }) => {
    await app.openCanvas();
    await app.click(await app.title(1));
    await expect(app.titleBox).toBeFocused();
    await expect(app.titleBox).toHaveValue("Space");
    // The old title is selected, and 0 and - don't zoom while typing.
    await page.keyboard.type("Uzay 2-0");
    await page.keyboard.press("Enter");
    await expect(app.titleBox).toHaveCount(0);
    expect(await app.calls("rename_group")).toEqual([{ id: 1, title: "Uzay 2-0" }]);
    await app.settle();
    expect(await app.drawn()).toContain("Uzay 2-0");
    expect(await app.drawn()).not.toContain("Space");
    await expect(app.canvas).toBeFocused();
  });

  test("clicking elsewhere saves the name too", async ({ app, page }) => {
    await app.openCanvas();
    await app.click(await app.title(2));
    await page.keyboard.type("Trials");
    await app.click(await app.at(BLANK));
    expect(await app.calls("rename_group")).toEqual([{ id: 2, title: "Trials" }]);
  });

  test("Esc keeps the old name and stays on the canvas", async ({ app, page }) => {
    await app.openCanvas();
    await app.click(await app.title(1));
    await page.keyboard.type("Mistake");
    await page.keyboard.press("Escape");
    await expect(app.titleBox).toHaveCount(0);
    await expect(app.canvas).toBeVisible();
    expect(await app.calls("rename_group")).toEqual([]);
  });

  test("an unchanged name is not saved as someone's own", async ({ app, page }) => {
    await app.openCanvas();
    await app.click(await app.title(1));
    await page.keyboard.press("Enter");
    expect(await app.calls("rename_group")).toEqual([]);
  });

  test("clearing the name asks for the automatic one", async ({ app, page }) => {
    await app.openCanvas();
    await app.click(await app.title(1));
    await page.keyboard.press("Delete");
    await page.keyboard.press("Enter");
    expect(await app.calls("rename_group")).toEqual([{ id: 1, title: "" }]);
    await app.settle();
    expect(await app.drawn()).toContain("Automatic");
  });

  test("the loose notes have no name to change", async ({ app }) => {
    await app.openCanvas();
    await app.click(await app.title(null));
    await expect(app.titleBox).toHaveCount(0);
  });
});

test.describe("moving notes", () => {
  test("to another group", async ({ app }) => {
    await app.openCanvas();
    await app.drag(await app.card(3), await app.card(5));
    const [move, ...more] = await app.calls("move_notes");
    expect(more).toEqual([]);
    expect(move).toMatchObject({ ids: [3], target: { group: 2 } });
    expect(move.x).toBeCloseTo(1320, -1);
    expect(move.y).toBeCloseTo(0, -1);
  });

  test("to an empty space, which starts a group there", async ({ app }) => {
    await app.openCanvas();
    await app.drag(await app.card(3), await app.at(BLANK));
    const [move] = await app.calls("move_notes");
    expect(move).toMatchObject({ ids: [3], target: "new" });
    expect(move.x).toBeCloseTo(BLANK.x, -1);
    expect(move.y).toBeCloseTo(BLANK.y, -1);
    expect(await app.drawn()).toContain("Made by hand");
  });

  test("out of a group to the loose notes", async ({ app }) => {
    await app.openCanvas();
    await app.drag(await app.card(4), await app.card(6));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [4], target: "loose" }]);
  });

  test("a loose note into a group", async ({ app }) => {
    await app.openCanvas();
    await app.drag(await app.card(6), await app.card(1));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [6], target: { group: 1 } }]);
  });

  test("dropping a note back in its own group changes nothing", async ({ app }) => {
    await app.openCanvas();
    await app.drag(await app.card(1), await app.card(2));
    expect(await app.calls("move_notes")).toEqual([]);
  });

  test("several, picked with Ctrl+click", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Control");
    for (const id of [1, 2, 4]) await app.click(await app.card(id));
    // A second click lets go of a note.
    await app.click(await app.card(2));
    await page.keyboard.up("Control");
    await app.drag(await app.card(4), await app.at(BLANK));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [4, 1], target: "new" }]);
  });

  test("several, picked with a box", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Shift");
    await app.drag(await app.at({ x: 500, y: 330 }), await app.at({ x: -160, y: -100 }));
    await page.keyboard.up("Shift");
    await app.drag(await app.card(2), await app.card(4));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [2, 1, 3], target: { group: 2 } }]);
  });

  test("a whole group stays the same group", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Control");
    for (const id of [4, 5]) await app.click(await app.card(id));
    await page.keyboard.up("Control");
    await app.drag(await app.card(4), await app.at(BLANK));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [4, 5], target: { group: 2 } }]);
  });

  test("only the picked notes move, and a move lets go of them", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Control");
    await app.click(await app.card(1));
    await page.keyboard.up("Control");
    await app.drag(await app.card(4), await app.card(3));
    await page.keyboard.press("0");
    await app.settle();
    await app.drag(await app.card(2), await app.card(5));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [4] }, { ids: [2] }]);
  });

  test("Esc cancels a drag, then the selection, then leaves", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Control");
    await app.click(await app.card(1));
    await page.keyboard.up("Control");
    await app.hold(await app.card(4), await app.at(BLANK));
    await page.keyboard.press("Escape");
    await page.mouse.up();
    await expect(app.canvas).toBeVisible();
    expect(await app.calls("move_notes")).toEqual([]);

    await page.keyboard.down("Control");
    await app.click(await app.card(1));
    await page.keyboard.up("Control");
    await page.keyboard.press("Escape");
    await expect(app.canvas).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(app.canvas).toHaveCount(0);
    await expect(app.editor).toBeFocused();
  });

  test("holding a note at the edge moves the view along", async ({ app, page }) => {
    await app.openCanvas();
    const from = await app.card(5);
    await app.hold(from, { x: 678, y: from.y });
    await page.waitForTimeout(400);
    await page.mouse.up();
    await app.settle();
    const edge = (await app.calls("move_notes"))[0];
    // Without following, the right edge of the window is at about 1500.
    expect(edge.x).toBeGreaterThan(1700);
  });

  test("a failed move puts the note back and says so", async ({ app, page }) => {
    await app.openCanvas();
    await page.evaluate(() => (window.app.failing = "move_notes"));
    await app.drag(await app.card(3), await app.card(5));
    await expect(page.locator(".error")).toContainText("The disk is full.");
    await page.evaluate(() => (window.app.failing = null));
    await page.keyboard.press("Control+-");
    await expect(app.canvas).toBeFocused();
  });
});

test("dragging an empty space moves the view and no notes", async ({ app, page }) => {
  await app.openCanvas();
  const from = await app.at(BLANK);
  await app.drag(from, { x: from.x + 100, y: from.y - 60 });
  expect(await app.calls("move_notes")).toEqual([]);
  // The note is now where the view was dragged to.
  const card = await app.card(1);
  await page.mouse.move(card.x + 100, card.y - 60);
  await expect(app.canvas).toHaveCSS("cursor", "pointer");
});

test("a click with a shaky hand still opens the note", async ({ app, page }) => {
  const near = { cards: NOTES.cards.slice(0, 3), titles: NOTES.titles };
  await app.openCanvas(near);
  const { x, y } = await app.card(2);
  await app.drag({ x, y }, { x: x + 2, y: y + 2 });
  await expect(app.canvas).toHaveCount(0);
  await expect(app.editor).toHaveValue("planets");
  expect(await app.calls("move_notes")).toEqual([]);
  await page.keyboard.type("!");
  await expect(app.editor).toHaveValue("planets!");
});
