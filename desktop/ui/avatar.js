// Hop's generated avatars, ported from AvatarSpec.kt / Avatar.kt: the same 32-byte seed draws the
// same picture on every device. A profile photo, when there is one, replaces it.
import { svg, h } from "./core.js";

const PALETTES = [
  [0x1F3A5F, 0xF2E8D5, 0xE4572E], [0x264653, 0xE9C46A, 0xF4F1EA], [0x3D405B, 0xE07A5F, 0xF2CC8F], [0x2F4858, 0x86BBD8, 0xF6AE2D],
  [0x0B3C49, 0xEDE6DB, 0xC8553D], [0x4A5859, 0xF4D6CC, 0xF4B860], [0x1B4332, 0xD8F3DC, 0x74C69D], [0x5F0F40, 0xFB8B24, 0xF2E9E4],
  [0x22223B, 0xC9ADA7, 0xF2E9E4], [0x355070, 0xEAAC8B, 0xE56B6F], [0x2D3142, 0xBFC0C0, 0xEF8354], [0x3A5A40, 0xDAD7CD, 0xA3B18A],
  [0x6D597A, 0xEAAC8B, 0xFFF1E6], [0x003049, 0xFCBF49, 0xEAE2B7], [0x432818, 0xFFE6A7, 0xBB9457], [0x1D3557, 0xA8DADC, 0xF1FAEE],
];
const PERMS = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
const SHAPES = ["quarter", "quarter", "quarter", "half", "half", "circle", "triangle", "none"];
const hex = (c) => "#" + c.toString(16).padStart(6, "0");

const cornerX = (r) => (r % 4 === 1 || r % 4 === 2 ? 0.5 : 0);
const cornerY = (r) => (r % 4 >= 2 ? 0.5 : 0);

export function spec(seed) {
  const b = (i) => (seed.length ? seed[i % seed.length] & 0xff : 0);
  const pal = PALETTES[b(0) % PALETTES.length];
  const perm = PERMS[b(2) % PERMS.length];
  const [c0, c1, c2] = [pal[perm[0]], pal[perm[1]], pal[perm[2]]];
  const sh = (kind, x, y, size, rotation, color, inset = 0) => ({ kind, x, y, size, rotation, color, inset });
  if (b(1) >= 192) {
    const rot = b(9) % 4;
    const v = b(8) % 3;
    const shapes = v === 0
      ? [sh("quarter", 0, 0, 1, rot, c1), sh("circle", cornerX(rot + 2), cornerY(rot + 2), 0.5, 0, c2, 0.18)]
      : v === 1
        ? [sh("half", 0, 0, 1, rot, c1), sh("half", 0.25, 0.25, 0.5, (rot + 2) % 4, c2)]
        : [sh("triangle", 0, 0, 1, rot, c1), sh("circle", 0.25, 0.25, 0.5, 0, c2)];
    return { background: c0, shapes };
  }
  const shapes = [];
  const flip = b(3) % 2;
  let drawn = 0;
  for (let tile = 0; tile < 4; tile++) {
    const col = tile % 2, row = Math.floor(tile / 2);
    const diagonal = (col + row + flip) % 2 === 0;
    const bg = diagonal ? c0 : c1;
    const other = diagonal ? c1 : c0;
    const byte = b(4 + tile);
    let kind = SHAPES[byte & 7];
    if (kind === "none" && tile - drawn >= 1) kind = "quarter";
    if (kind !== "none") drawn++;
    const rotation = (byte >> 3) & 3;
    const fg = ((byte >> 5) & 1) === 0 ? c2 : other;
    shapes.push(sh("square", col * 0.5, row * 0.5, 0.5, 0, bg));
    if (kind !== "none") shapes.push(sh("shape:" + kind, col * 0.5, row * 0.5, 0.5, rotation, fg));
  }
  return { background: c0, shapes: shapes.map((s) => (s.kind.startsWith("shape:") ? { ...s, kind: s.kind.slice(6) } : s)) };
}

function shapeEl(s) {
  const u = 100;
  const x = s.x * u, y = s.y * u, z = s.size * u;
  const fill = hex(s.color);
  let el;
  switch (s.kind) {
    case "square": el = svg("rect", { x, y, width: z + 0.5, height: z + 0.5, fill }); break;
    case "quarter": el = svg("path", { d: `M${x} ${y}L${x + z} ${y}A${z} ${z} 0 0 1 ${x} ${y + z}Z`, fill }); break;
    case "half": el = svg("path", { d: `M${x} ${y + z}A${z / 2} ${z / 2} 0 0 1 ${x + z} ${y + z}Z`, fill }); break;
    case "circle": el = svg("circle", { cx: x + z / 2, cy: y + z / 2, r: (z / 2) * (1 - 2 * s.inset), fill }); break;
    case "triangle": el = svg("path", { d: `M${x} ${y}L${x} ${y + z}L${x + z} ${y + z}Z`, fill }); break;
    default: return null;
  }
  if (s.rotation) el.setAttribute("transform", `rotate(${s.rotation * 90} ${x + z / 2} ${y + z / 2})`);
  return el;
}

const cache = new Map();
function fromSeed(b64seed) {
  let s = cache.get(b64seed);
  if (!s) {
    const bin = atob(b64seed);
    const seed = Uint8Array.from(bin, (c) => c.charCodeAt(0));
    const sp = spec(seed);
    s = svg("svg", { viewBox: "0 0 100 100", width: "100%", height: "100%", "aria-hidden": "true" },
      svg("rect", { width: 100, height: 100, fill: hex(sp.background) }),
      ...sp.shapes.map(shapeEl));
    cache.set(b64seed, s);
  }
  return s.cloneNode(true);
}

/** A person's avatar at `size` px: their photo if set, else the generated picture. */
export function avatar(p, size = 40) {
  const box = h("span", { class: "avatar", style: { width: size + "px", height: size + "px" } });
  if (p.avatar_image) {
    box.append(h("img", { src: "data:image/webp;base64," + p.avatar_image, alt: "", draggable: "false" }));
  } else {
    box.append(fromSeed(p.avatar_seed));
  }
  return box;
}
