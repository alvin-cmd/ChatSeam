// Render the transparent, small-size version of the mark for the MCP catalog.
// Run with --write to regenerate the two PNG files from the vector source.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import {createRequire} from "node:module";

const require = createRequire(import.meta.url);
const {chromium} = require(process.env.CHATSEAM_PLAYWRIGHT || "playwright-core");
const assets = new URL("../plugin/assets/", import.meta.url);
const source = await fs.readFile(new URL("sidebar.svg", assets), "utf8");
const browser = await chromium.launch(process.env.CHATSEAM_BROWSER
  ? {executablePath:process.env.CHATSEAM_BROWSER} : {channel:"msedge"});
try {
  const page = await browser.newPage();
  for (const [theme, ink] of [["light", "#252525"], ["dark", "#f5f5f5"]]) {
    const file = new URL("sidebar-" + theme + ".png", assets);
    const svg = source.replace("currentColor", ink);
    const png = await page.evaluate(async svg => {
      const img = new Image();
      img.src = "data:image/svg+xml;base64," + btoa(svg);
      await img.decode();
      const c = document.createElement("canvas");
      c.width = c.height = 64;
      c.getContext("2d").drawImage(img, 0, 0, 64, 64);
      return c.toDataURL();
    }, svg);
    if (process.argv.includes("--write")) {
      await fs.writeFile(file, Buffer.from(png.split(",")[1], "base64"));
    }
    const bytes = await fs.readFile(file);
    const stats = await page.evaluate(async ([asset, expected]) => {
      const decode = async src => {
        const img = new Image();
        img.src = src;
        await img.decode();
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = 16;
        const ctx = canvas.getContext("2d");
        ctx.drawImage(img, 0, 0, 16, 16);
        return ctx.getImageData(0, 0, 16, 16).data;
      };
      const [a, b] = await Promise.all([decode(asset), decode(expected)]);
      let area = 0, delta = 0;
      for (let i=0; i<a.length; i+=4) {
        area += a[i+3]/255;
        delta += Math.abs(a[i+3]-b[i+3]) + Math.abs(a[i]-b[i])*a[i+3]/255;
      }
      return {area, delta:delta/256, corner:a[3]};
    }, ["data:image/png;base64," + bytes.toString("base64"), png]);
    assert.equal(stats.corner, 0);
    assert.ok(stats.area > 36 && stats.area < 112, "Mark must stay visible and transparent");
    assert.ok(stats.delta < 6, "Run node scripts/sidebar-icons.mjs --write after changing sidebar.svg");
    console.log("PASS", theme, "sidebar mark at 16px", bytes.length, "bytes");
  }
} finally {
  await browser.close();
}
