import type { Page } from "@playwright/test";
import { expect, test, type App } from "./app";

const talk = (page: Page) => page.getByRole("button", { name: "Talk" });
const footer = (page: Page) => page.locator("footer");
const listening = (app: App, session = 1) => app.emit("voice", { kind: "listening", session });
const words = (app: App, text: string, session = 1) =>
  app.emit("voice", { kind: "words", session, text });
const ended = (app: App, problem: string | null = null, session = 1) =>
  app.emit("voice", { kind: "ended", session, problem });

/** Longer than a press that leaves the microphone on. */
const HELD = 500;

test.describe("talking", () => {
  test("holding the button writes until it is let go", async ({ app, page }) => {
    await app.open();
    await talk(page).hover();
    await page.mouse.down();
    expect(await app.calls("start_listening")).toEqual([{ session: 1 }]);
    await expect(talk(page)).toHaveAttribute("aria-pressed", "true");
    await listening(app);
    await expect(footer(page)).toContainText("Listening");
    await words(app, " Buy");
    await words(app, " milk");
    await expect(app.editor).toHaveValue("Buy milk");
    await page.waitForTimeout(HELD);
    await page.mouse.up();
    expect(await app.calls("stop_listening")).toEqual([{ session: 1 }]);
    await expect(talk(page)).toHaveAttribute("aria-pressed", "false");
    await expect(footer(page)).toContainText("Writing the last words");
    await words(app, " and eggs.");
    await ended(app);
    await expect(footer(page)).toBeEmpty();
    // The caret never left the note.
    await page.keyboard.type(" Bread.");
    await expect(app.editor).toHaveValue("Buy milk and eggs. Bread.");
    await expect.poll(async () => (await app.calls("save_note")).at(-1)?.content).toBe(
      "Buy milk and eggs. Bread.",
    );
  });

  test("a short press leaves the microphone on until the next one", async ({ app, page }) => {
    await app.open();
    await talk(page).click();
    await listening(app);
    await page.waitForTimeout(HELD);
    expect(await app.calls("stop_listening")).toEqual([]);
    await words(app, " milk");
    await talk(page).click();
    expect(await app.calls("stop_listening")).toEqual([{ session: 1 }]);
    expect(await app.calls("start_listening")).toHaveLength(1);
  });

  for (const key of ["m", "M"]) {
    test(`Ctrl+${key} works like the button, held or pressed`, async ({ app, page }) => {
      await app.open();
      await page.keyboard.down("Control");
      await page.keyboard.down(key);
      await listening(app);
      // Held keys repeat.
      await page.keyboard.down(key);
      await page.waitForTimeout(HELD);
      await page.keyboard.up(key);
      await page.keyboard.up("Control");
      expect(await app.calls("start_listening")).toHaveLength(1);
      expect(await app.calls("stop_listening")).toEqual([{ session: 1 }]);
      await ended(app);

      await page.keyboard.press(`Control+${key}`);
      await listening(app, 2);
      expect(await app.calls("stop_listening")).toHaveLength(1);
      await page.keyboard.press(`Control+${key}`);
      expect(await app.calls("stop_listening")).toEqual([{ session: 1 }, { session: 2 }]);
      await expect(app.editor).toHaveValue("");
    });
  }

  test("letting go of Ctrl first, or leaving the window, ends it too", async ({ app, page }) => {
    await app.open();
    await page.keyboard.down("Control");
    await page.keyboard.down("m");
    await page.waitForTimeout(HELD);
    await page.keyboard.up("Control");
    await page.keyboard.up("m");
    expect(await app.calls("stop_listening")).toHaveLength(1);
    await ended(app);

    await page.keyboard.down("Control");
    await page.keyboard.down("m");
    await page.waitForTimeout(HELD);
    await page.evaluate(() => window.dispatchEvent(new Event("blur")));
    expect(await app.calls("stop_listening")).toHaveLength(2);
  });

  test("talking again before the last words are in keeps the order and the state", async ({ app, page }) => {
    await app.open();
    await page.keyboard.press("Control+m");
    await listening(app);
    await page.keyboard.press("Control+m");
    await page.keyboard.press("Control+m");
    await listening(app, 2);
    await words(app, " one", 1);
    await ended(app, null, 1);
    await expect(footer(page)).toContainText("Listening");
    await words(app, " two", 2);
    await expect(app.editor).toHaveValue("one two");
  });
});

test.describe("where the words go", () => {
  test("in the middle of a note, with the right spaces", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("buy bread");
    for (let step = 0; step < 5; step++) await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("Control+m");
    await words(app, " fresh");
    await words(app, "ly baked");
    await expect(app.editor).toHaveValue("buy freshly baked bread");
  });

  test("over the selected text", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("milk");
    await page.keyboard.press("Control+a");
    await page.keyboard.press("Control+m");
    await words(app, " Süt");
    await words(app, " al.");
    await expect(app.editor).toHaveValue("Süt al.");
  });

  test("on a new line and after typed words", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("Shop");
    await page.keyboard.press("Control+m");
    await words(app, " today");
    await page.keyboard.press("Enter");
    await words(app, " Milk");
    await expect(app.editor).toHaveValue("Shop today\nMilk");
  });

  test("Ctrl+Z takes them back", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("milk");
    await page.keyboard.press("Control+m");
    await words(app, " eggs");
    await expect(app.editor).toHaveValue("milk eggs");
    await page.keyboard.press("Control+z");
    await expect(app.editor).not.toHaveValue("milk eggs");
  });

  test("long notes scroll along", async ({ app, page }) => {
    await app.open();
    await page.keyboard.press("Control+m");
    for (let line = 0; line < 12; line++) await words(app, " one more sentence".repeat(12));
    const hidden = await app.editor.evaluate(
      (element) => element.scrollHeight - element.clientHeight - element.scrollTop,
    );
    expect(hidden).toBeLessThan(40);
  });

  test("the last words reach a note that was just put away", async ({ app, page }) => {
    await app.open();
    await page.keyboard.press("Control+m");
    await listening(app);
    await words(app, " Call");
    await page.keyboard.press("Escape");
    await expect.poll(() => app.calls("hide_window")).toHaveLength(1);
    expect(await app.calls("stop_listening")).toEqual([{ session: 1 }]);
    await words(app, " Ada");
    await ended(app);
    await expect.poll(() => page.evaluate(() => window.app.cards.map((card) => card.text))).toEqual([
      "Call Ada",
    ]);
    await expect(app.editor).toHaveValue("");
  });

  test("a note is made even if every word comes after leaving", async ({ app, page }) => {
    await app.open();
    await page.keyboard.press("Control+m");
    await page.keyboard.press("Control+n");
    await page.keyboard.type("typed");
    await words(app, " Spoken");
    await words(app, " note");
    await ended(app);
    await expect(app.editor).toHaveValue("typed");
    await expect
      .poll(() => page.evaluate(() => window.app.cards.map((card) => card.text).sort()))
      .toEqual(["Spoken note", "typed"]);
  });

  test("words that come while the canvas is open are on the page after it", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("milk");
    await page.keyboard.press("Control+m");
    await listening(app);
    await page.keyboard.press("Control+-");
    await expect(app.canvas).toBeFocused();
    expect(await app.calls("stop_listening")).toEqual([{ session: 1 }]);
    await words(app, " and eggs");
    await ended(app);
    await expect(app.canvas).toBeFocused();
    await expect(talk(page)).toHaveCount(0);
    await page.keyboard.press("Control+m");
    expect(await app.calls("start_listening")).toHaveLength(1);
    await page.keyboard.press("Escape");
    await expect(app.editor).toHaveValue("milk and eggs");
  });

  test("a deleted note doesn't come back", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("milk");
    await expect.poll(() => app.calls("save_note")).not.toHaveLength(0);
    await page.keyboard.press("Control+m");
    await listening(app);
    await page.keyboard.press("Control+d");
    await expect(footer(page)).toContainText("Note deleted");
    await words(app, " and eggs");
    await ended(app);
    await page.waitForTimeout(400);
    expect(await page.evaluate(() => window.app.cards)).toEqual([]);
    await expect(app.editor).toHaveValue("");
  });

  test("quitting waits for the last words", async ({ app, page }) => {
    await app.open();
    await page.keyboard.press("Control+m");
    await listening(app);
    await app.emit("quit");
    await expect.poll(() => app.calls("stop_listening")).toHaveLength(1);
    expect(await app.calls("quit")).toEqual([]);
    await words(app, " Call Ada");
    await ended(app);
    await expect.poll(() => app.calls("quit")).toHaveLength(1);
    expect(await page.evaluate(() => window.app.cards[0].text)).toBe("Call Ada");
  });
});

test.describe("the first time", () => {
  test("it asks before downloading, shows how far it is, and says when it is ready", async ({ app, page }) => {
    await app.open({ missing: 790_432_000 });
    await page.keyboard.type("milk");
    await page.keyboard.press("Control+m");
    await expect(footer(page)).toContainText("Download speech to text, needed once (790 MB)");
    expect(await app.calls("fetch_speech")).toEqual([]);
    await page.keyboard.press("Control+m");
    expect(await app.calls("fetch_speech")).toHaveLength(1);
    await app.emit("speech-model", { kind: "progress", percent: 34 });
    await expect(footer(page)).toContainText("Downloading speech to text: 34%");

    // Writing goes on, and pressing again does nothing.
    await page.keyboard.press("Control+m");
    await page.keyboard.press("Control+n");
    await page.keyboard.type("eggs");
    await expect(footer(page)).toContainText("34%");
    expect(await app.calls("start_listening")).toHaveLength(1);

    await page.evaluate(() => (window.app.missing = null));
    await app.emit("speech-model", { kind: "done" });
    await expect(footer(page)).toContainText("Voice is ready");
    await page.keyboard.press("Control+m");
    await listening(app, 2);
    await words(app, " and milk", 2);
    await expect(app.editor).toHaveValue("eggs and milk");
  });

  test("the offer can be clicked, and goes away with the page", async ({ app, page }) => {
    await app.open({ missing: 790_432_000 });
    await talk(page).click();
    await expect(footer(page)).toContainText("Download speech to text");
    await page.keyboard.press("Control+n");
    await expect(footer(page)).toBeEmpty();
    await talk(page).click();
    await footer(page).getByRole("button", { name: "Download speech to text" }).click();
    expect(await app.calls("fetch_speech")).toHaveLength(1);
  });

  test("a download that stops can be tried again", async ({ app, page }) => {
    await app.open({ missing: 790_432_000 });
    await page.keyboard.press("Control+m");
    await page.keyboard.press("Control+m");
    await app.emit("speech-model", { kind: "failed" });
    await footer(page).getByRole("button", { name: "The download stopped. Try again" }).click();
    expect(await app.calls("fetch_speech")).toHaveLength(2);
    await expect(footer(page)).toContainText("Downloading speech to text: 0%");
  });
});

test.describe("problems", () => {
  test("a missing microphone is explained, and the next press tries again", async ({ app, page }) => {
    await app.open();
    await page.keyboard.type("milk");
    await page.keyboard.press("Control+m");
    await ended(app, "No microphone was found. Connect one and try again.");
    await expect(page.locator(".error")).toHaveText(
      "No microphone was found. Connect one and try again.",
    );
    await expect(talk(page)).toHaveAttribute("aria-pressed", "false");
    await page.keyboard.press("Control+m");
    await expect(page.locator(".error")).toHaveCount(0);
    expect(await app.calls("start_listening")).toEqual([{ session: 1 }, { session: 2 }]);
  });

  test("words said before the microphone broke are kept", async ({ app, page }) => {
    await app.open();
    await page.keyboard.press("Control+m");
    await listening(app);
    await words(app, " Call Ada");
    await ended(app, "The microphone stopped working.");
    await expect(app.editor).toHaveValue("Call Ada");
    await expect(page.locator(".error")).toHaveText("The microphone stopped working.");
  });
});
