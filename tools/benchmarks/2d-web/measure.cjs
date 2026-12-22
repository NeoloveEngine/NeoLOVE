const assert = require("node:assert/strict");
const { createHash } = require("node:crypto");
const path = require("node:path");
const { chromium } = require("playwright");

async function measure(browser, bundle, referenceFrames) {
  const page = await browser.newPage({
    viewport: { width: 960, height: 540 },
    deviceScaleFactor: 1,
  });
  try {
    const messages = [];
    page.on("console", (message) => messages.push(message.text()));
    await page.route("http://neolove.test/**", (route) => {
      const asset = new URL(route.request().url()).pathname.slice(1) || "index.html";
      return route.fulfill({ path: path.join(bundle, asset) });
    });
    await page.addInitScript(() => {
      const browserRaf = window.requestAnimationFrame;
      let engineTick;
      let timestamp = performance.now();
      window.requestAnimationFrame = function (callback) {
        if (callback.name !== "MainLoop_runner") return browserRaf.call(window, callback);
        engineTick = callback;
        return 1;
      };
      window.benchmarkReady = () => !!engineTick;
      window.benchmarkFrame = () => {
        const nextTick = engineTick;
        engineTick = undefined;
        const start = performance.now();
        nextTick(timestamp += 1000 / 60);
        return performance.now() - start;
      };
    });
    await page.goto("http://neolove.test/");
    await page.waitForFunction(() => window.benchmarkReady());

    for (let mode = 0; mode <= 4; mode++) {
      await page.keyboard.press(String(mode));
      const timings = await page.evaluate(() => {
        for (let i = 0; i < 40; i++) window.benchmarkFrame();
        const samples = Array.from({ length: 100 }, () => window.benchmarkFrame());
        samples.sort((a, b) => a - b);
        return {
          medianMs: (samples[49] + samples[50]) / 2,
          p95Ms: samples[94],
          meanMs: samples.reduce((total, sample) => total + sample, 0) / samples.length,
        };
      });
      assert.ok(messages.includes("BENCH MODE " + mode), messages.join("\n"));
      const frame = await page.evaluate(() => document.querySelector("canvas").toDataURL());
      const frameHash = createHash("sha256").update(frame).digest("hex");
      if (referenceFrames.has(mode)) {
        assert.equal(frameHash, referenceFrames.get(mode), `Frame differs in mode ${mode}`);
      } else {
        assert.ok(!Array.from(referenceFrames.values()).includes(frameHash), `Duplicate frame in mode ${mode}`);
        referenceFrames.set(mode, frameHash);
      }
      console.log(JSON.stringify({ bundle, mode, ...timings, frameHash }));
    }

    await page.keyboard.down("a");
    await page.evaluate(() => { window.benchmarkFrame(); window.benchmarkFrame(); });
    await page.keyboard.up("a");
    await page.evaluate(() => window.benchmarkFrame());
    await page.keyboard.press("a");
    await page.evaluate(() => window.benchmarkFrame());
    assert.deepEqual(messages.filter((s) => /^BENCH (PRESS|RELEASE)/.test(s)), [
      "BENCH PRESS true", "BENCH RELEASE false",
      "BENCH PRESS false", "BENCH RELEASE false",
    ]);
  } finally {
    await page.close();
  }
}

async function main() {
  const bundles = process.argv.slice(2).map((bundle) => path.resolve(bundle));
  if (!bundles.length) throw new Error("Pass at least one exported dist/webasm directory");
  const browser = await chromium.launch({ args: ["--disable-gpu"] });
  try {
    console.log("Chromium " + browser.version());
    const referenceFrames = new Map();
    for (const bundle of bundles) await measure(browser, bundle, referenceFrames);
  } finally {
    await browser.close();
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
