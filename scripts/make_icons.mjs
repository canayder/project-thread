// Draws every icon of the app from src-tauri/icons/icon.svg, and from icon-small.svg for the sizes
// where that one turns muddy. Run it with `node scripts/make_icons.mjs` after changing either.
import { chromium } from "@playwright/test";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";

const ICONS = new URL("../src-tauri/icons/", import.meta.url);
const STORE = new URL("store/", ICONS);
const drawing = (name) => readFileSync(new URL(name, ICONS)).toString("base64");
const full = drawing("icon.svg");
const small = drawing("icon-small.svg");

const browser = await chromium.launch();
const page = await browser.newPage();

/** A square picture. The drawing fills `share` of its width, and the rest is transparent. */
async function draw(size, share = 1) {
  const width = Math.round(size * share);
  await page.setViewportSize({ width: size, height: size });
  await page.setContent(
    `<style>body { margin: 0; height: 100vh; display: grid; place-items: center }</style>
     <img width="${width}" height="${width}"
       src="data:image/svg+xml;base64,${width <= 32 ? small : full}">`,
  );
  return page.screenshot({ omitBackground: true });
}

/** One file with a picture for each size. */
function ico(pictures) {
  const start = Buffer.alloc(6 + 16 * pictures.length);
  start.writeUInt16LE(1, 2);
  start.writeUInt16LE(pictures.length, 4);
  let offset = start.length;
  pictures.forEach(({ size, png }, index) => {
    const at = 6 + 16 * index;
    start.writeUInt8(size % 256, at);
    start.writeUInt8(size % 256, at + 1);
    start.writeUInt16LE(1, at + 4);
    start.writeUInt16LE(32, at + 6);
    start.writeUInt32LE(png.length, at + 8);
    start.writeUInt32LE(offset, at + 12);
    offset += png.length;
  });
  return Buffer.concat([start, ...pictures.map(({ png }) => png)]);
}

const pictures = [];
// The window and the tray use the first one.
for (const size of [32, 16, 24, 48, 64, 256]) pictures.push({ size, png: await draw(size) });
writeFileSync(new URL("icon.ico", ICONS), ico(pictures));
writeFileSync(new URL("notification.png", ICONS), await draw(128));

rmSync(STORE, { recursive: true, force: true });
mkdirSync(STORE);
const save = async (name, ...how) => writeFileSync(new URL(`${name}.png`, STORE), await draw(...how));
// Windows picks the closest of these for the taskbar, the Start menu and its lists.
for (const size of [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256]) {
  await save(`Square44x44Logo.targetsize-${size}`, size);
}
for (const scale of [100, 125, 150, 200, 400]) {
  const sized = (size) => Math.round((size * scale) / 100);
  await save(`Square44x44Logo.scale-${scale}`, sized(44));
  await save(`Square150x150Logo.scale-${scale}`, sized(150), 0.6);
  await save(`StoreLogo.scale-${scale}`, sized(50));
}
await browser.close();
