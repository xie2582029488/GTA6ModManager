// Renders src/logo.svg into the Tauri icon set found in src-tauri/icons:
// the PNGs (bundle icons + Windows store logos), icon.ico (Windows exe / taskbar) and icon.icns (macOS).
// Run with: node scripts/make-icons.mjs   (needs: npm i --no-save @resvg/resvg-js)
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const svg = readFileSync(join(root, "src/logo.svg"), "utf8");
const out = join(root, "src-tauri/icons");
mkdirSync(out, { recursive: true });

const png = (size) => new Resvg(svg, { fitTo: { mode: "width", value: size } }).render().asPng();

// --- PNG set used by Tauri bundles and the Windows store logos
const pngs = {
  "32x32.png": 32,
  "64x64.png": 64,
  "128x128.png": 128,
  "128x128@2x.png": 256,
  "icon.png": 512,
  "Square30x30Logo.png": 30,
  "Square44x44Logo.png": 44,
  "Square71x71Logo.png": 71,
  "Square89x89Logo.png": 89,
  "Square107x107Logo.png": 107,
  "Square142x142Logo.png": 142,
  "Square150x150Logo.png": 150,
  "Square284x284Logo.png": 284,
  "Square310x310Logo.png": 310,
  "StoreLogo.png": 50,
};
for (const [name, size] of Object.entries(pngs)) writeFileSync(join(out, name), png(size));

// --- ICO: header + one PNG entry per size (PNG-compressed icons since Windows Vista)
const icoSizes = [16, 24, 32, 48, 64, 128, 256];
const icoImgs = icoSizes.map((s) => ({ s, data: png(s) }));
const icoHead = Buffer.alloc(6 + 16 * icoImgs.length);
icoHead.writeUInt16LE(0, 0);
icoHead.writeUInt16LE(1, 2);
icoHead.writeUInt16LE(icoImgs.length, 4);
let off = icoHead.length;
icoImgs.forEach(({ s, data }, i) => {
  const b = 6 + i * 16;
  icoHead.writeUInt8(s >= 256 ? 0 : s, b);
  icoHead.writeUInt8(s >= 256 ? 0 : s, b + 1);
  icoHead.writeUInt8(0, b + 2);
  icoHead.writeUInt8(0, b + 3);
  icoHead.writeUInt16LE(1, b + 4);
  icoHead.writeUInt16LE(32, b + 6);
  icoHead.writeUInt32LE(data.length, b + 8);
  icoHead.writeUInt32LE(off, b + 12);
  off += data.length;
});
writeFileSync(join(out, "icon.ico"), Buffer.concat([icoHead, ...icoImgs.map((i) => i.data)]));

// --- ICNS: PNG-based chunks for macOS
const icnsTypes = [
  ["icp4", 16],
  ["icp5", 32],
  ["icp6", 64],
  ["ic07", 128],
  ["ic08", 256],
  ["ic09", 512],
];
const chunks = icnsTypes.map(([type, size]) => {
  const data = png(size);
  const head = Buffer.alloc(8);
  head.write(type, 0, 4, "ascii");
  head.writeUInt32BE(8 + data.length, 4);
  return Buffer.concat([head, data]);
});
const icnsBody = Buffer.concat(chunks);
const icnsHead = Buffer.alloc(8);
icnsHead.write("icns", 0, 4, "ascii");
icnsHead.writeUInt32BE(8 + icnsBody.length, 4);
writeFileSync(join(out, "icon.icns"), Buffer.concat([icnsHead, icnsBody]));

console.log(`icons written: ${Object.keys(pngs).length} png, ico ${icoSizes.length} sizes, icns ${icnsTypes.length} chunks`);
