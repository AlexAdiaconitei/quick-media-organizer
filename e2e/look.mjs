/** What a machine can tell about how a screen looks. */
import { readdir, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { join } from "node:path";
import { expect } from "playwright/test";

const axe = createRequire(import.meta.url).resolve("axe-core/axe.min.js");

/**
 * Texts that do not fit, and what can be scrolled sideways. A name that ends in
 * dots is fine if the whole of it is in a tooltip.
 *
 * @param {import("playwright/test").Page} page @returns {Promise<string[]>}
 */
export const cutTexts = (page) =>
  page.evaluate(() => {
    const found = /** @type {string[]} */ ([]);
    const say = (/** @type {string} */ what, /** @type {Element} */ element) =>
      found.push(`${what}: <${element.localName} class="${element.getAttribute("class") ?? ""}"> ${
        (element.textContent ?? "").trim().replace(/\s+/g, " ").slice(0, 80)}`);
    const { clientWidth: width, clientHeight: height } = document.documentElement;
    for (const element of document.querySelectorAll("body *")) {
      if (element.closest("svg, [aria-hidden=true]") || !element.checkVisibility({ visibilityProperty: true })) continue;
      const { clip, clipPath, overflowX, overflowY, textOverflow } = getComputedStyle(element);
      // Only for screen readers.
      if (clip !== "auto" || clipPath !== "none") continue;
      const wide = element.scrollWidth - element.clientWidth > 1 && element.clientWidth > 0;
      if (wide && /auto|scroll/.test(overflowX)) say("sideways", element);
      const hasText = [...element.childNodes].some((node) => node.nodeType === 3 && node.data.trim());
      if (!hasText) continue;
      if (wide && !/visible|auto|scroll/.test(overflowX)) {
        const isKnown = textOverflow === "ellipsis" && element.closest("[title], [aria-label]");
        if (!isKnown) say("cut", element);
        // Dots after one letter are no name.
        else if (element.clientWidth < 40) say("squeezed", element);
      }
      if (element.scrollHeight - element.clientHeight > 3 && /hidden|clip/.test(overflowY)) {
        const isClamped = getComputedStyle(element).webkitLineClamp !== "none";
        if (!isClamped) say("cut below", element);
      }
      // Its own words, which can stick out of a box that is on screen.
      const range = document.createRange();
      range.selectNodeContents(element);
      const box = range.getBoundingClientRect();
      const scrolls = (/** @type {Element | null} */ box) => {
        for (let one = box; one; one = one.parentElement) {
          const style = getComputedStyle(one);
          if (/auto|scroll|hidden/.test(style.overflowY + style.overflowX)) return true;
        }
        return false;
      };
      const outside = box.right > width + 1 || box.left < -1 || box.bottom > height + 1 || box.top < -1;
      if (outside && !scrolls(element.parentElement) && textOverflow !== "ellipsis") say("off screen", element);
    }
    // Two texts on the same place, with nothing between them.
    const texts = [...document.querySelectorAll("body *")].flatMap((element) => {
      const node = [...element.childNodes].find((child) => child.nodeType === 3 && child.data.trim());
      if (!node || !element.checkVisibility({ visibilityProperty: true, opacityProperty: true })) return [];
      const range = document.createRange();
      range.selectNodeContents(node);
      const { left, top, right, bottom } = range.getBoundingClientRect();
      const box = element.getBoundingClientRect();
      const cuts = getComputedStyle(element).overflowX !== "visible";
      return [{ element, left, top, right: cuts ? Math.min(right, box.right) : right, bottom }];
    });
    for (const [index, one] of texts.entries()) {
      for (const other of texts.slice(index + 1)) {
        const [left, right] = [Math.max(one.left, other.left), Math.min(one.right, other.right)];
        const [top, bottom] = [Math.max(one.top, other.top), Math.min(one.bottom, other.bottom)];
        if (right - left < 4 || bottom - top < 4) continue;
        const stack = document.elementsFromPoint((left + right) / 2, (top + bottom) / 2);
        const [first, second] = [stack.indexOf(one.element), stack.indexOf(other.element)].sort((a, b) => a - b);
        if (first < 0) continue;
        const isCovered = stack.slice(0, second).some((above) => {
          const [, alpha = "1"] = /rgba\(.*, ([\d.]+)\)/.exec(getComputedStyle(above).backgroundColor) ?? [];
          return Number(alpha) > 0.6;
        });
        if (!isCovered) say(`over “${(other.element.textContent ?? "").trim().slice(0, 40)}”`, one.element);
      }
    }
    for (const button of document.querySelectorAll("button")) {
      if (!button.checkVisibility() || getComputedStyle(button).whiteSpace !== "nowrap") continue;
      if (button.scrollWidth - button.clientWidth > 1) say("cut", button);
    }
    return [...new Set(found)];
  });

/** @param {import("playwright/test").Page} page @returns {Promise<string[]>} */
export async function accessProblems(page) {
  // Through CDP: the CSP of the app lets no other script in.
  if (!(await page.evaluate(() => "axe" in window))) await page.evaluate(await readFile(axe, "utf8"));
  return page.evaluate(async () => {
    const { violations } = await /** @type {any} */ (window).axe.run(document, {
      rules: { "target-size": { enabled: true } },
      resultTypes: ["violations"],
    });
    // What is dragged on the timeline can be typed in a field next to it.
    const canBeTyped = (/** @type {{ target: string[] }} */ { target }) =>
      !!document.querySelector(target[0])?.matches(".handle, .playhead, .part-body");
    return violations
      .filter(({ impact }) => impact === "serious" || impact === "critical")
      .flatMap(({ id, impact, nodes }) =>
        nodes.filter((node) => id !== "target-size" || !canBeTyped(node)).map(({ target, failureSummary }) =>
          `${impact} ${id}: ${target.join(" ")} ${failureSummary.replace(/\s+/g, " ").slice(0, 200)}`));
  });
}

/** The groups of texts: `batch`, `editor`... */
const GROUPS = (async () => {
  const dir = join(import.meta.dirname, "..", "src", "lib", "i18n");
  const files = (await readdir(dir)).filter((name) => !/test|index/.test(name));
  const codes = await Promise.all(files.map((name) => readFile(join(dir, name), "utf8")));
  return codes.flatMap((code) => [...code.matchAll(/^ {4}(\w+): \{/gm)].map((match) => match[1]));
})();

/**
 * The name of a text where the text should be, as in "batch.run.start".
 *
 * @param {import("playwright/test").Page} page @returns {Promise<string[]>}
 */
export const namesOfTexts = async (page) =>
  page.evaluate((groups) => {
    const name = new RegExp(`(?<![\\w./\\\\-])(?:${groups.join("|")})(?:\\.[a-z]\\w*)+(?![\\w/\\\\])`, "g");
    const attributes = ["aria-label", "aria-description", "title", "placeholder", "alt"];
    const texts = [...document.querySelectorAll("body, body *")].flatMap((element) => [
      ...[...element.childNodes].map((node) => (node.nodeType === 3 ? (node.textContent ?? "") : "")),
      ...attributes.map((attribute) => element.getAttribute(attribute) ?? ""),
    ]);
    return [...new Set(texts.flatMap((text) => text.match(name) ?? []))];
  }, await GROUPS);

/** @param {import("playwright/test").Page} page @param {string} name */
export async function expectGoodLooks(page, name) {
  // Nothing half way through a fade.
  await page.evaluate(() => Promise.allSettled(document.getAnimations()
    .filter(({ effect }) => effect?.getComputedTiming().endTime !== Infinity)
    .map(({ finished }) => finished)));
  expect.soft(await namesOfTexts(page), `${name}: texts that are missing`).toEqual([]);
  expect.soft(await cutTexts(page), `${name}: texts that do not fit`).toEqual([]);
  expect.soft(await accessProblems(page), `${name}: axe`).toEqual([]);
}
