/**
 * Drives the timeline in a real browser, over its demonstration page: a made-up
 * two hour video at 25 fps, so nothing depends on the backend nor on a file.
 *
 *   pnpm test:timeline
 *
 * QMO_DEV_PORT picks the port, as in development. QMO_SHOTS=<folder> also saves screenshots.
 */
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { after, before, beforeEach, test } from "node:test";
import { chromium } from "playwright";
import { createServer } from "vite";

import { devPort } from "./dev-port.mjs";

const PORT = devPort(process.env);
const PAGE = `http://localhost:${PORT}/timeline-demo`;
const SHOTS = process.env.QMO_SHOTS;
const HOUR = 3_600_000;

let server;
let browser;
let page;
let errors;

before(async () => {
  server = await createServer({ server: { port: PORT, strictPort: true }, logLevel: "error" });
  await server.listen();
  browser = await chromium.launch();
});

after(async () => {
  await browser?.close();
  await server?.close();
});

beforeEach(async () => {
  await page?.close();
  page = await browser.newPage({ viewport: { width: 1320, height: 900 } });
  errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("console", (message) => message.type() === "error" && errors.push(message.text()));
});

async function open(query = "") {
  await page.goto(`${PAGE}?${query}`);
  await page.waitForSelector("canvas[data-frame]");
}

const slider = (name) => page.getByRole("slider", { name, exact: true });
const value = async (name) => Number(await slider(name).getAttribute("aria-valuenow"));
const partCount = () => page.locator(".part").count();
const frame = () => page.locator("canvas").getAttribute("data-frame").then(Number);
const playhead = () => value("Playhead");

async function box(locator) {
  const found = await locator.boundingBox();
  assert.ok(found, "element is not on screen");
  return found;
}

/** A point of the track, from 0 to 1 across. */
async function trackPoint(ratio) {
  const { x, y, width, height } = await box(page.locator(".track"));
  return { x: x + width * ratio, y: y + height / 2, width };
}

async function drag(locator, dx, { release = true } = {}) {
  const { x, y, width, height } = await box(locator);
  const from = { x: x + width / 2, y: y + height / 2 };
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + dx, from.y, { steps: 8 });
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  if (release) await page.mouse.up();
}

test("dragging an edge shows its frame, and undo takes it back in one step", async () => {
  await open();
  const { width } = await trackPoint(0);
  await drag(slider("End of part 1"), -width / 2, { release: false });
  const end = await value("End of part 1");
  assert.ok(Math.abs(end - HOUR) < 60_000, `ended at ${end}`);
  assert.equal(await frame(), end / 40);
  assert.equal(await playhead(), 0, "the playhead waits until the drag ends");
  await page.mouse.up();
  assert.equal(await playhead(), end);

  await page.keyboard.press("Control+z");
  assert.equal(await value("End of part 1"), 2 * HOUR);
  await page.keyboard.press("Control+Shift+Z");
  assert.equal(await value("End of part 1"), end);
  assert.deepEqual(errors, []);
});

test("Escape gives up a drag", async () => {
  await open();
  await drag(slider("End of part 1"), -300, { release: false });
  await page.keyboard.press("Escape");
  await page.mouse.up();
  assert.equal(await value("End of part 1"), 2 * HOUR);
});

test("an edge cannot be dragged over its neighbour, and sticks to the playhead", async () => {
  await open("parts=4");
  const { width } = await trackPoint(0);
  await drag(slider("End of part 2"), width / 2);
  assert.equal(await value("End of part 2"), await value("Start of part 3"));

  await page.getByLabel("Current time").fill("1:55:00");
  await page.keyboard.press("Enter");
  const target = await box(slider("Playhead"));
  const handle = await box(slider("End of part 4"));
  await drag(slider("End of part 4"), target.x + 1 - (handle.x + handle.width) + 4);
  assert.equal(await value("End of part 4"), 6_900_000);
});

test("the wheel zooms around the pointer, and Shift+wheel moves", async () => {
  await open();
  const point = await trackPoint(0.75);
  await page.mouse.click(point.x, point.y);
  const time = await playhead();
  for (let i = 0; i < 12; i += 1) await page.mouse.wheel(0, -100);
  await page.waitForFunction(
    () => Number.parseFloat(document.querySelector(".minimap-window").style.width) < 2,
  );
  const line = await box(slider("Playhead"));
  assert.ok(Math.abs(line.x + 1 - point.x) < 3, "the time under the pointer moved");
  assert.equal(await playhead(), time);

  await page.keyboard.down("Shift");
  await page.mouse.wheel(0, 200);
  await page.keyboard.up("Shift");
  await page.waitForFunction(
    (x) => document.querySelector(".playhead").getBoundingClientRect().x < x - 150,
    line.x,
  );
});

test("splits, removes and undoes with the keyboard alone", async () => {
  await open();
  await page.getByLabel("Current time").fill("0:10:00");
  await page.keyboard.press("Enter");
  await page.keyboard.press("s");
  assert.equal(await partCount(), 2);
  await page.getByRole("button", { name: "Part 1, from 0:00:00 to 0:10:00" }).focus();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Delete");
  assert.equal(await partCount(), 1);
  assert.equal(await value("Start of part 1"), 600_000);
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  assert.equal(await partCount(), 1);
  assert.equal(await value("Start of part 1"), 0);
});

test("marks a stretch, removes it and restores it with a click", async () => {
  await open();
  const from = await trackPoint(0.4);
  await page.mouse.click(from.x, from.y);
  await page.keyboard.press("i");
  const to = await trackPoint(0.6);
  await page.mouse.click(to.x, to.y);
  await page.keyboard.press("o");
  await page.keyboard.press("Delete");
  assert.equal(await partCount(), 2);
  await page.locator(".restore").click();
  assert.equal(await partCount(), 1);
});

test("reaches one exact frame of two hours by zoom, by typing and with the arrows", async () => {
  await open();
  await page.getByLabel("Current time").fill("1:23:45.040");
  await page.keyboard.press("Enter");
  assert.equal(await frame(), 125_626);
  await page.keyboard.press("s");

  // Close enough to aim at a frame by hand: 24 px each.
  const zoomIn = page.getByRole("button", { name: "Zoom in" });
  for (let i = 0; i < 14; i += 1) await zoomIn.click();
  await drag(slider("End of part 1"), -24 * 3);
  assert.equal(await value("End of part 1"), 5_025_040 - 3 * 40);
  assert.equal(await frame(), 125_623);

  // The edge keeps the focus: the arrows finish the job.
  await page.keyboard.press("ArrowRight");
  assert.equal(await value("End of part 1"), 5_025_040 - 2 * 40);
  await page.keyboard.press("Shift+ArrowLeft");
  assert.equal(await value("End of part 1"), 5_025_040 - 27 * 40);
});

test("edges are reachable by keyboard, with a name and a readable value", async () => {
  await open("parts=2");
  await page.getByRole("button", { name: /^Part 2,/ }).focus();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Tab");
  const focused = await page.evaluate(() => {
    const { ariaLabel, ariaValueText, role } = document.activeElement;
    return { ariaLabel, ariaValueText, role };
  });
  assert.deepEqual(focused, {
    role: "slider",
    ariaLabel: "Start of part 2",
    ariaValueText: "1:00:00.000",
  });
  await page.keyboard.press("ArrowRight");
  assert.equal(await value("Start of part 2"), HOUR + 40);
});

test("plays, speeds up and stops", async () => {
  await open();
  await page.locator(".timeline").focus();
  await page.keyboard.press("l");
  await page.keyboard.press("l");
  await page.waitForFunction(() => Number(document.querySelector("canvas").dataset.frame) > 20);
  await page.keyboard.press("k");
  const stopped = await frame();
  await page.waitForTimeout(150);
  assert.equal(await frame(), stopped);
  assert.equal(await playhead(), stopped * 40);
});

test("dragging over 50 parts of two hours stays above 50 fps", async (t) => {
  await open("parts=50");
  assert.equal(await partCount(), 50);
  // Two zoom steps leave some room between edges and most parts on screen.
  const handle = slider("End of part 25");
  await page.getByLabel("Current time").fill("1:00:00");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Zoom in" }).click();

  const { x, y, width, height } = await box(handle);
  await page.mouse.move(x + width / 2, y + height / 2);
  await page.mouse.down();
  const measuring = page.evaluate(
    () =>
      new Promise((resolve) => {
        const times = [];
        const ends = new Set();
        const node = document.querySelector('[data-edge="end"][data-id="25"]');
        const tick = (now) => {
          times.push(now);
          ends.add(node.getAttribute("aria-valuenow"));
          if (now - times[0] < 4000) return requestAnimationFrame(tick);
          const gaps = times.slice(1).map((time, i) => time - times[i]).sort((a, b) => a - b);
          resolve({
            fps: (1000 * gaps.length) / (times.at(-1) - times[0]),
            p95: gaps[Math.floor(gaps.length * 0.95)],
            worst: gaps.at(-1),
            positions: ends.size,
          });
        };
        requestAnimationFrame(tick);
      }),
  );
  let done = false;
  void measuring.then(() => (done = true));
  for (let i = 0; !done; i += 1) {
    await page.mouse.move(x + width / 2 + Math.sin(i / 12) * 14, y + height / 2);
  }
  await page.mouse.up();
  const { fps, p95, worst, positions } = await measuring;
  t.diagnostic(`${fps.toFixed(1)} fps, p95 ${p95.toFixed(1)} ms, worst ${worst.toFixed(1)} ms`);
  assert.ok(positions > 10, `the edge only took ${positions} positions`);
  assert.ok(fps >= 50, `${fps.toFixed(1)} fps`);
});

test("fits the smallest window in both languages", async () => {
  if (SHOTS) await mkdir(SHOTS, { recursive: true });
  for (const [width, height] of [[900, 600], [1320, 900]]) {
    await page.setViewportSize({ width, height });
    for (const locale of ["en", "es"]) {
      const shot = async (state) => {
        const overflow = await page.evaluate(() => {
          const root = document.querySelector(".timeline");
          return root.scrollWidth > root.clientWidth || root.getBoundingClientRect().bottom > innerHeight;
        });
        assert.equal(overflow, false, `${state} overflows at ${width} in ${locale}`);
        if (SHOTS) await page.screenshot({ path: join(SHOTS, `${state}-${locale}-${width}.png`) });
      };
      await open(`locale=${locale}`);
      await shot("whole");
      await open(`locale=${locale}&parts=5`);
      const point = await trackPoint(0.3);
      await page.mouse.click(point.x, point.y);
      await shot("selected");
      await page.keyboard.press("i");
      const other = await trackPoint(0.55);
      await page.mouse.click(other.x, other.y);
      await shot("marked");
      await page.keyboard.press("Escape");
      await drag(page.locator('[data-edge="end"]').nth(1), -60, { release: false });
      await shot("dragging");
      await page.mouse.up();
      const zoomIn = page.getByRole("button", { name: locale === "en" ? "Zoom in" : "Acercar" });
      for (let i = 0; i < 7; i += 1) await zoomIn.click();
      await shot("zoomed");
      await open(`locale=${locale}&parts=50`);
      await shot("fifty");
    }
  }
  assert.deepEqual(errors, []);
});

test("pictures and sound go behind the parts, which still work", async () => {
  for (const [locale, width, height] of [["en", 1320, 900], ["es", 1320, 900], ["en", 900, 600], ["es", 900, 600]]) {
    await page.setViewportSize({ width, height });
    await open(`backdrop=1&parts=3&locale=${locale}`);
    assert.ok((await page.locator(".backdrop img").count()) >= 5);
    const painted = await page.locator(".backdrop canvas").evaluate((canvas) => {
      const { data } = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height);
      return data.some((value) => value > 0);
    });
    assert.ok(painted, "the sound is not drawn");
    if (SHOTS) {
      await mkdir(SHOTS, { recursive: true });
      await page.screenshot({ path: join(SHOTS, `timeline-backdrop-${locale}-${width}.png`) });
    }
  }
  const parts = await partCount();
  await page.locator(".part").nth(1).click();
  await page.keyboard.press("Delete");
  assert.equal(await partCount(), parts - 1);
  assert.deepEqual(errors, []);

  await open("parts=3");
  assert.equal(await page.locator(".backdrop").count(), 0);
});
