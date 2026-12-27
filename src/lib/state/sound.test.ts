import { expect, it } from "vitest";

import { Sound } from "./sound.svelte";

it("starts as the option says, until something else is chosen or the option changes", () => {
  let option = false;
  const sound = new Sound(() => option);
  expect(sound.on).toBe(false);
  sound.toggle();
  expect(sound.on).toBe(true);
  expect(option).toBe(false);

  option = true;
  expect(sound.on).toBe(true);
  sound.toggle();
  expect(sound.on).toBe(false);
  option = false;
  expect(sound.on).toBe(false);
});

it("is silent at zero, and never on without being heard", () => {
  const sound = new Sound(() => true);
  sound.setVolume(0.4);
  sound.setVolume(-1);
  expect([sound.on, sound.volume]).toEqual([false, 0]);
  sound.toggle();
  expect([sound.on, sound.volume]).toEqual([true, 1]);
  sound.setVolume(0.4);
  sound.toggle();
  expect([sound.on, sound.volume]).toEqual([false, 0.4]);
  sound.toggle();
  expect([sound.on, sound.volume]).toEqual([true, 0.4]);
});
