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

  test("notes moved together can be moved one by one afterwards", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Control");
    for (const id of [1, 4]) await app.click(await app.card(id));
    await page.keyboard.up("Control");
    await app.drag(await app.card(1), await app.at(BLANK));
    await page.keyboard.press("0");
    await app.settle();
    await app.drag(await app.card(4), await app.card(2));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [1, 4] }, { ids: [4] }]);
  });

  test("a note dropped just outside its group leaves it", async ({ app }) => {
    await app.openCanvas();
    // Still over the spot that the note itself came from.
    await app.drag(await app.card(5), await app.at({ x: 1440, y: 0 }));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [5], target: "new" }]);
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

test.describe("moving a group", () => {
  test("by its title, with all of its notes", async ({ app }) => {
    await app.openCanvas();
    const from = await app.title(1);
    const start = await app.at({ x: 0, y: 0 });
    const end = await app.at({ x: 528, y: 552 });
    await app.drag(from, { x: from.x + end.x - start.x, y: from.y + end.y - start.y });
    const [move, ...more] = await app.calls("move_group");
    expect(more).toEqual([]);
    expect(move.id).toBe(1);
    expect(move.x).toBeCloseTo(528, -1);
    expect(move.y).toBeCloseTo(552, -1);
    // It is still the same group with the same name, and no note was moved out of it.
    expect(await app.calls("move_notes")).toEqual([]);
    expect(await app.calls("rename_group")).toEqual([]);
    await expect(app.titleBox).toHaveCount(0);
    expect(await app.drawn()).toEqual(expect.arrayContaining(["Space", "Tests"]));
    await expect(app.canvas).toBeVisible();
  });

  test("it follows the pointer, title included", async ({ app, page }) => {
    await app.openCanvas();
    const before = await app.picture();
    const from = await app.title(1);
    await app.hold(from, { x: from.x + 60, y: from.y + 90 });
    await app.settle();
    expect(await app.picture({ inUse: true })).not.toBe(before);
    // Everything is still drawn, once.
    const drawn = await app.drawn();
    for (const title of ["Space", "Tests", "Loose notes"]) {
      expect(drawn.filter((text) => text === title)).toHaveLength(1);
    }
    await expect(app.canvas).toHaveCSS("cursor", "grabbing");
    // Back where it came from, it looks as if nothing had happened.
    await page.mouse.move(from.x, from.y);
    expect(await app.picture({ inUse: true })).toBe(before);
    await page.mouse.up();
  });

  test("from far away, where notes can't be picked up", async ({ app }) => {
    const far = { id: 7, text: "far", group: null, x: 0, y: 9200 };
    await app.openCanvas({ ...NOTES, cards: [...NOTES.cards, far] });
    const from = await app.title(1);
    await app.drag(from, { x: from.x - 80, y: from.y + 60 });
    expect(await app.calls("move_group")).toMatchObject([{ id: 1 }]);
  });

  test("dropped on another group, the two don't merge", async ({ app }) => {
    await app.openCanvas();
    await app.drag(await app.title(1), await app.card(5));
    expect(await app.calls("move_group")).toMatchObject([{ id: 1 }]);
    expect(await app.calls("move_notes")).toEqual([]);
  });

  test("the loose notes move together too", async ({ app }) => {
    await app.openCanvas();
    const from = await app.title(null);
    await app.drag(from, { x: from.x + 100, y: from.y });
    expect(await app.calls("move_group")).toMatchObject([{ id: null }]);
  });

  test("a group without notes can be moved", async ({ app }) => {
    const titles = { ...NOTES.titles, 9: "Lisbon trip" };
    await app.openCanvas({ ...NOTES, titles, empty: [{ id: 9, x: 1056, y: 736 }] });
    const from = await app.title(9);
    await app.drag(from, { x: from.x - 60, y: from.y });
    expect(await app.calls("move_group")).toMatchObject([{ id: 9 }]);
    expect(await app.drawn()).toEqual(expect.arrayContaining(["Lisbon trip", "Drag notes here"]));
  });

  test("a click with a shaky hand still renames", async ({ app }) => {
    await app.openCanvas();
    const { x, y } = await app.title(1);
    await app.drag({ x, y }, { x: x + 2, y: y + 2 });
    await expect(app.titleBox).toBeFocused();
    expect(await app.calls("move_group")).toEqual([]);
  });

  test("picked notes elsewhere stay where they are", async ({ app, page }) => {
    await app.openCanvas();
    await page.keyboard.down("Control");
    await app.click(await app.card(4));
    await page.keyboard.up("Control");
    const from = await app.title(1);
    await app.drag(from, { x: from.x, y: from.y + 80 });
    expect(await app.calls("move_group")).toMatchObject([{ id: 1 }]);
    expect(await app.calls("move_notes")).toEqual([]);
  });

  test("Esc puts it back", async ({ app, page }) => {
    await app.openCanvas();
    const before = await app.picture();
    const from = await app.title(1);
    await app.hold(from, { x: from.x + 60, y: from.y + 90 });
    await page.keyboard.press("Escape");
    await page.mouse.up();
    expect(await app.picture()).toBe(before);
    await expect(app.canvas).toBeVisible();
    expect(await app.calls("move_group")).toEqual([]);
  });

  test("holding it at the edge moves the view along", async ({ app, page }) => {
    await app.openCanvas();
    const from = await app.title(2);
    await app.hold(from, { x: 678, y: from.y });
    await page.waitForTimeout(400);
    await page.mouse.up();
    await app.settle();
    const [move] = await app.calls("move_group");
    const right = (await app.at({ x: 0, y: 0 })).x;
    const step = (await app.at({ x: 264, y: 0 })).x - right;
    expect(move.x).toBeGreaterThan(((678 - from.x) / step) * 264 + 200);
  });

  test("notes that arrive meanwhile don't disturb it", async ({ app, page }) => {
    await app.openCanvas();
    const from = await app.title(1);
    await app.hold(from, { x: from.x + 60, y: from.y });
    await page.evaluate(() => {
      window.app.cards.push({ id: 8, text: "saturn", group: 1, x: 264, y: 184, done: false });
      window.app.emit("arranged", null);
    });
    await app.settle();
    const drawn = await app.drawn();
    expect(drawn.filter((text) => text === "Space")).toHaveLength(1);
    await page.mouse.up();
    await app.settle();
    expect(await app.calls("move_group")).toMatchObject([{ id: 1 }]);
  });

  test("a failed move puts it back and says so", async ({ app, page }) => {
    await app.openCanvas();
    await page.evaluate(() => (window.app.failing = "move_group"));
    const from = await app.title(1);
    await app.drag(from, { x: from.x + 60, y: from.y });
    await expect(page.locator(".error")).toContainText("The disk is full.");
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

test.describe("a group that starts with a title", () => {
  const EMPTY = { ...NOTES, empty: [{ id: 9, x: 1056, y: 736 }] };
  const TITLED = { ...EMPTY, titles: { ...NOTES.titles, 9: "Lisbon trip" } };

  test("double-click an empty space, type a title and press Enter", async ({ app, page }) => {
    await app.openCanvas();
    const spot = await app.at(BLANK);
    await app.doubleClick(spot);
    await expect(app.titleBox).toBeFocused();
    await expect(app.titleBox).toHaveValue("");
    const box = (await app.titleBox.boundingBox())!;
    expect(Math.abs(box.x + box.width / 2 - spot.x)).toBeLessThan(3);
    expect(Math.abs(box.y + box.height / 2 - spot.y)).toBeLessThan(16);

    await page.keyboard.type("Lisbon trip");
    await page.keyboard.press("Enter");
    const [added, ...more] = await app.calls("add_group");
    expect(more).toEqual([]);
    expect(added.title).toBe("Lisbon trip");
    // The group goes below its title.
    expect(added.x).toBeCloseTo(BLANK.x, -1);
    expect(added.y).toBeGreaterThan(BLANK.y + 100);
    await app.settle();
    expect(await app.drawn()).toEqual(expect.arrayContaining(["Lisbon trip", "Drag notes here"]));
    await expect(app.canvas).toBeFocused();
  });

  for (const [name, keys] of [
    ["Esc", ["L", "Escape"]],
    ["no title", ["Enter"]],
    ["only spaces", ["Space", "Space", "Enter"]],
  ] as const) {
    test(`${name} adds nothing`, async ({ app, page }) => {
      await app.openCanvas();
      await app.doubleClick(await app.at(BLANK));
      for (const key of keys) await page.keyboard.press(key);
      await expect(app.titleBox).toHaveCount(0);
      await expect(app.canvas).toBeVisible();
      expect(await app.calls("add_group")).toEqual([]);
    });
  }

  test("a double-click on a group does not ask for a title", async ({ app }) => {
    await app.openCanvas();
    // Between two notes of one group.
    await app.doubleClick(await app.at({ x: 132, y: 0 }));
    await expect(app.titleBox).toHaveCount(0);
  });

  test("notes can be dragged into it", async ({ app }) => {
    await app.openCanvas(TITLED);
    await app.drag(await app.card(6), await app.at({ x: 1056, y: 736 }));
    expect(await app.calls("move_notes")).toMatchObject([{ ids: [6], target: { group: 9 } }]);
    expect(await app.drawn()).not.toContain("Drag notes here");
    expect(await app.drawn()).toContain("Lisbon trip");
  });

  test("it can be renamed", async ({ app, page }) => {
    await app.openCanvas(TITLED);
    await app.click(await app.title(9));
    await expect(app.titleBox).toHaveValue("Lisbon trip");
    await page.keyboard.type("Porto");
    await page.keyboard.press("Enter");
    expect(await app.calls("rename_group")).toEqual([{ id: 9, title: "Porto" }]);
  });

  test("its cross removes it", async ({ app }) => {
    await app.openCanvas(TITLED);
    await app.click(await app.at({ x: 1056 + 100, y: 736 - 60 }));
    expect(await app.calls("rename_group")).toEqual([{ id: 9, title: "" }]);
    expect(await app.drawn()).not.toContain("Lisbon trip");
  });

  test("it shows on a canvas without notes", async ({ app }) => {
    await app.openCanvas({ titles: { 9: "Lisbon trip" }, empty: [{ id: 9, x: 0, y: 0 }] });
    expect(await app.drawn()).toEqual(expect.arrayContaining(["Lisbon trip", "Drag notes here"]));
  });
});
