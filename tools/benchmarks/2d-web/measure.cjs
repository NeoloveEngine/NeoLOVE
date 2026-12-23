const assert = require("node:assert/strict");
const { createHash } = require("node:crypto");
const path = require("node:path");
const { chromium } = require("playwright");

const modes = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "l"];

// How two frames differ, for a change that isn't meant to be pixel exact.
function compareFrames(page, before, after) {
  return page.evaluate(async (urls) => {
    const [a, b] = await Promise.all(urls.map(async (url) => {
      const image = new Image();
      image.src = url;
      await image.decode();
      const ctx = Object.assign(document.createElement("canvas"), { width: image.width, height: image.height })
        .getContext("2d");
      ctx.drawImage(image, 0, 0);
      return ctx.getImageData(0, 0, image.width, image.height).data;
    }));
    let pixels = 0, largest = 0;
    for (let i = 0; i < a.length; i += 4) {
      const difference = Math.max(...[0, 1, 2, 3].map((c) => Math.abs(a[i + c] - b[i + c])));
      pixels += difference > 0;
      largest = Math.max(largest, difference);
    }
    return { pixels, largest };
  }, [before, after]);
}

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

    for (const mode of modes) {
      await page.keyboard.press(mode);
      const [frameMs, p95Ms, paintedMs] = await page.evaluate(() => {
        const sample = (count, run) => {
          const samples = Array.from({ length: count }, run).sort((a, b) => a - b);
          return [(samples[count / 2 - 1] + samples[count / 2]) / 2, samples[Math.floor(count * 0.95)]];
        };
        for (let i = 0; i < 40; i++) window.benchmarkFrame();
        const callback = sample(100, window.benchmarkFrame);
        // The browser paints a canvas later, and skips frames that nobody sees.
        // Reading a pixel back makes it paint each one.
        const ctx = document.querySelector("canvas").getContext("2d");
        const painted = sample(60, () => {
          const start = performance.now();
          window.benchmarkFrame();
          ctx.getImageData(0, 0, 1, 1);
          return performance.now() - start;
        });
        return [...callback, painted[0]];
      });
      assert.ok(messages.includes("BENCH MODE " + mode), messages.join("\n"));
      const frame = await page.evaluate(() => document.querySelector("canvas").toDataURL());
      const frameHash = createHash("sha256").update(frame).digest("hex").slice(0, 16);
      let same = "reference";
      if (!referenceFrames.has(mode)) {
        assert.ok(!Array.from(referenceFrames.values()).includes(frame), `Duplicate frame in mode ${mode}`);
        referenceFrames.set(mode, frame);
      } else {
        same = referenceFrames.get(mode) === frame || await compareFrames(page, referenceFrames.get(mode), frame);
      }
      console.log(JSON.stringify({ bundle, mode, frameMs, p95Ms, paintedMs, frameHash, same }));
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
  const gpu = process.argv.includes("--gpu");
  const bundles = process.argv.slice(2).filter((arg) => arg !== "--gpu").map((bundle) => path.resolve(bundle));
  if (!bundles.length) throw new Error("Pass at least one exported dist/webasm directory");
  const browser = await chromium.launch({
    args: gpu ? ["--enable-gpu", "--ignore-gpu-blocklist", "--use-angle=vulkan"] : ["--disable-gpu"],
  });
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
