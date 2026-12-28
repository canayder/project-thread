import { expect, test } from "./app";

test.describe("pin", () => {
  test("the button turns it on and off", async ({ app, page }) => {
    await app.open();
    const pin = page.getByRole("button", { name: "Keep on top" });
    await expect(pin).toHaveAttribute("aria-pressed", "false");
    await pin.click();
    await expect(pin).toHaveAttribute("aria-pressed", "true");
    await pin.click();
    await expect(pin).toHaveAttribute("aria-pressed", "false");
    expect(await app.calls("set_pinned")).toEqual([{ pinned: true }, { pinned: false }]);
  });

  test("Ctrl+P works while writing and on the canvas", async ({ app, page }) => {
    await app.open();
    const pin = page.getByRole("button", { name: "Keep on top" });
    await page.keyboard.type("milk");
    await page.keyboard.press("Control+p");
    await expect(pin).toHaveAttribute("aria-pressed", "true");
    await page.keyboard.type(" and eggs");
    await expect(app.editor).toHaveValue("milk and eggs");

    await page.keyboard.press("Control+-");
    await expect(app.canvas).toBeFocused();
    await page.keyboard.press("Control+p");
    await expect(pin).toHaveAttribute("aria-pressed", "false");
  });

  test("it is remembered at the next start", async ({ app, page }) => {
    await app.open({ start: { pinned: true } });
    const pin = page.getByRole("button", { name: "Keep on top" });
    await expect(pin).toHaveAttribute("aria-pressed", "true");
  });

  test("it stays off when the window can't be pinned", async ({ app, page }) => {
    await app.open();
    await page.evaluate(() => (window.app.failing = "set_pinned"));
    await page.keyboard.press("Control+p");
    await expect(page.locator(".error")).toContainText("The disk is full.");
    const pin = page.getByRole("button", { name: "Keep on top" });
    await expect(pin).toHaveAttribute("aria-pressed", "false");
  });
});

test.describe("transparency", () => {
  test("one press, drag and release sets it", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("milk");
    const icon = page.getByRole("button", { name: "Transparency" });
    const slider = page.locator(".slider");
    const box = (await icon.boundingBox())!;
    const from = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    await expect(slider).toHaveCount(0);

    // The slider is 96 pixels for 70%.
    await app.hold(from, { x: from.x + 48, y: from.y + 5 });
    await expect(slider).toContainText("35%");
    await expect(page.locator(".page")).toHaveAttribute("style", /--solid: 65%/);
    expect(await app.calls("set_transparency")).toEqual([]);

    await page.mouse.up();
    await expect(slider).toHaveCount(0);
    expect(await app.calls("set_transparency")).toEqual([{ transparency: 35 }]);

    // The caret never left the note.
    await page.keyboard.type(" and eggs");
    await expect(app.editor).toHaveValue("milk and eggs");
  });

  test("it stops at 0% and 70%, and starts from where it was", async ({ app, page }) => {
    await app.open({ start: { transparency: 35 } });
    const icon = page.getByRole("button", { name: "Transparency" });
    const slider = page.locator(".slider");
    const box = (await icon.boundingBox())!;
    const from = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    await app.hold(from, from);
    await expect(slider).toContainText("35%");
    await page.mouse.move(from.x + 400, from.y);
    await expect(slider).toContainText("70%");
    await page.mouse.move(from.x - 400, from.y);
    await expect(slider).toContainText(/\b0%/);
    await page.mouse.up();
    expect(await app.calls("set_transparency")).toEqual([{ transparency: 0 }]);
  });

  test("a click without dragging changes nothing", async ({ app, page }) => {
    await app.open({ start: { transparency: 20 } });
    await page.getByRole("button", { name: "Transparency" }).click();
    await expect(page.locator(".page")).toHaveAttribute("style", /--solid: 80%/);
    await expect(page.locator(".slider")).toHaveCount(0);
  });
});
