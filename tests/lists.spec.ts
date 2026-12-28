import { expect, test } from "./app";

const ENTER = ["Enter"];
const cases: [string, (string | string[])[], string][] = [
  ["/checkbox and a space", ["/checkbox milk"], "☐ milk"],
  [
    "/checkbox and Enter, until an empty item",
    ["/checkbox", ENTER, "milk", ENTER, "eggs", ENTER, ENTER, "after"],
    "☐ milk\n☐ eggs\nafter",
  ],
  ["square brackets", ["Shop", ENTER, "[] milk", ENTER, "eggs"], "Shop\n☐ milk\n☐ eggs"],
  ["a dash", ["- a", ENTER, "b", ENTER, ENTER, "c"], "• a\n• b\nc"],
  ["numbers", ["1. a", ENTER, "b"], "1. a\n2. b"],
  ["undo", ["- ", ["Control+z"]], "-"],
  ["nothing in the middle of a line", ["a - b [] c /list d"], "a - b [] c /list d"],
];

for (const [name, keys, expected] of cases) {
  test(`lists: ${name}`, async ({ app, page }) => {
    await app.open();
    for (const key of keys) {
      if (typeof key === "string") await page.keyboard.type(key);
      else await page.keyboard.press(key[0]);
    }
    await expect(app.editor).toHaveValue(expected);
  });
}

test("clicking a checkbox ticks it, and typing goes on in that item", async ({ app, page }) => {
  await app.open();
  await page.keyboard.type("[] milk");
  const box = (await app.editor.boundingBox())!;
  const padding = await app.editor.evaluate((element) => {
    const style = getComputedStyle(element);
    return { left: parseFloat(style.paddingLeft), top: parseFloat(style.paddingTop) };
  });
  await page.mouse.click(box.x + padding.left + 6, box.y + padding.top + 12);
  await expect(app.editor).toHaveValue("☑ milk");
  await page.keyboard.type("!");
  await expect(app.editor).toHaveValue("☑ milk!");
});
