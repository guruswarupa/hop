// Confirmation dialogs must report the person's real answer. (A bug once reported "no" first, so Sign out,
// Delete, Block and Leave all silently did nothing.) Runs against a minimal fake page, no browser needed.
// Run: node --test desktop/tests/dialogs.test.mjs
import test from "node:test";
import assert from "node:assert/strict";

class El {
  constructor(tag) { this.tag = tag; this.nodeType = 1; this.children = []; this.attrs = {}; this.listeners = {}; this.parent = null; this.style = {}; this.className = ""; }
  get isConnected() { return this.parent === "root" || (this.parent instanceof El && this.parent.isConnected); }
  append(...kids) { for (const k of kids) { if (k instanceof El) k.parent = this; this.children.push(k); } }
  remove() { const p = this.parent; if (p instanceof El) p.children = p.children.filter((c) => c !== this); this.parent = null; }
  setAttribute(k, v) { this.attrs[k] = v; }
  addEventListener(ev, fn) { (this.listeners[ev] ||= []).push(fn); }
  text() { return this.children.map((c) => (typeof c === "string" ? c : c.nodeType === 3 ? c.data : c.text())).join(""); }
  find(pred) { if (pred(this)) return this; for (const c of this.children) { if (c instanceof El) { const f = c.find(pred); if (f) return f; } } return null; }
  click() { (this.listeners.click || []).forEach((fn) => fn({ target: this })); }
}
const modalHost = new El("div");
modalHost.parent = "root";
const docListeners = {};
globalThis.document = {
  getElementById: () => modalHost,
  createElement: (t) => new El(t),
  createTextNode: (data) => ({ nodeType: 3, data }),
  addEventListener: (ev, fn) => (docListeners[ev] ||= []).push(fn),
  removeEventListener: (ev, fn) => { docListeners[ev] = (docListeners[ev] || []).filter((f) => f !== fn); },
};
globalThis.window = { __TAURI__: { core: { invoke() {} }, event: { listen() {} } } };
const { confirmDialog } = await import("../ui/core.js");

const button = (label) => modalHost.find((e) => e.tag === "button" && e.text() === label);
const settle = () => new Promise((r) => setTimeout(r, 5));

test("the action button answers yes", async () => {
  const answer = confirmDialog("Sign out?", "Removes the account.", "Sign out", true);
  button("Sign out").click();
  assert.equal(await answer, true);
  assert.equal(modalHost.children.length, 0, "the dialog closes");
});

test("cancel answers no", async () => {
  const answer = confirmDialog("Delete?", "Gone.", "Delete");
  button("Cancel").click();
  assert.equal(await answer, false);
  assert.equal(modalHost.children.length, 0);
});

test("pressing Escape answers no", async () => {
  const answer = confirmDialog("Block?", "…", "Block");
  (docListeners.keydown || []).forEach((fn) => fn({ key: "Escape" }));
  assert.equal(await answer, false);
  assert.equal(modalHost.children.length, 0);
});

test("a second dialog after a yes still works", async () => {
  const first = confirmDialog("One", "…", "Do it");
  button("Do it").click();
  assert.equal(await first, true);
  await settle();
  const second = confirmDialog("Two", "…", "Again");
  button("Again").click();
  assert.equal(await second, true);
});
