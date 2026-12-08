// The generated avatar must match the Android app's AvatarSpec exactly: same seed, same picture.
// Run: node --test desktop/tests
import test from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";

// avatar.js pulls in core.js, which expects Tauri's globals; the pure drawing logic needs none of it.
globalThis.window = { __TAURI__: { core: { invoke() {} }, event: { listen() {} } } };
const { spec } = await import("../ui/avatar.js");

const seed = (i) => Uint8Array.from(createHash("sha256").update(`seed-${i}`).digest());

test("a known seed draws the same picture as on Android", () => {
  const s = spec(Uint8Array.from({ length: 32 }, (_, i) => i));
  assert.equal(s.background, 0xF2E8D5);
  assert.deepEqual(s.shapes.map((x) => x.kind), ["square", "half", "square", "circle", "square", "triangle", "square"]);
});

test("the same seed always gives the same avatar", () => {
  for (let i = 0; i < 200; i++) assert.deepEqual(spec(seed(i)), spec(Uint8Array.from(seed(i))));
});

test("seeds give varied avatars, about a quarter of them heroes", () => {
  const specs = Array.from({ length: 1000 }, (_, i) => spec(seed(i)));
  assert.ok(new Set(specs.map((s) => JSON.stringify(s))).size > 950);
  const heroes = specs.filter((s) => s.shapes.length === 2).length;
  assert.ok(heroes >= 180 && heroes <= 320, `heroes ${heroes}`);
});

test("grid avatars show at least three figures", () => {
  for (let i = 0; i < 2000; i++) {
    const s = spec(seed(i));
    if (s.shapes.length > 2) assert.ok(s.shapes.filter((x) => x.kind !== "square").length >= 3, `seed ${i}`);
  }
});

test("figures contrast with their tile and stay inside the square", () => {
  for (let i = 0; i < 2000; i++) {
    const s = spec(seed(i));
    for (const f of s.shapes) {
      assert.ok(f.x >= 0 && f.y >= 0 && f.x + f.size <= 1 + 1e-9 && f.y + f.size <= 1 + 1e-9, `seed ${i}`);
      if (f.kind !== "square" && s.shapes.length > 2) {
        const tile = s.shapes.find((t) => t.kind === "square" && t.x === f.x && t.y === f.y);
        assert.notEqual(tile.color, f.color, `seed ${i}`);
      }
    }
  }
});

test("short and empty seeds do not crash", () => {
  spec(new Uint8Array(0));
  spec(Uint8Array.from([1, 2, 3]));
});
