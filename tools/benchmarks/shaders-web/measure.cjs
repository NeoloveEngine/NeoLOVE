const assert = require('node:assert/strict');
const { createHash } = require('node:crypto');
const path = require('node:path');
const { chromium } = require('playwright');

async function measure(browser, dir, mode, referenceFrames) {
  const page = await browser.newPage({ viewport: {width:960,height:540}, deviceScaleFactor:1 });
  try {
    const logs = [];
    const driver = await page.evaluate(() => {
      const gl = document.createElement("canvas").getContext("webgl");
      if (!gl) return null;
      const debug = gl.getExtension("WEBGL_debug_renderer_info");
      return debug ? gl.getParameter(debug.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER);
    });
    assert.ok(driver, "WebGL is unavailable in this Chromium configuration");
    page.on("console", m => { logs.push(m.text()); });
    page.on("pageerror", e => logs.push(e.message));
    await page.route('http://neolove.test/**', route => {
      const name = new URL(route.request().url()).pathname.slice(1) || 'index.html';
      return route.fulfill({ path:path.join(dir,name) });
    });
    await page.addInitScript(() => {
      const original = window.requestAnimationFrame;
      let callback;
      let timestamp = performance.now();
      window.requestAnimationFrame = fn => {
        if (fn.name !== 'MainLoop_runner') return original.call(window, fn);
        callback = fn;
        return 1;
      };
      window.readyForBenchmark = () => !!callback;
      const counters = window.shaderCounters = {};
      for (const method of ['compileShader', 'getShaderParameter', 'linkProgram', 'getProgramParameter',
        'getUniformLocation', 'drawArrays']) {
        const fn = WebGLRenderingContext.prototype[method];
        const count = { calls: 0, ms: 0 };
        counters[method] = count;
        WebGLRenderingContext.prototype[method] = function (...args) {
          if (method === "getProgramParameter" && count.calls === 0) {
            counters.linksBeforeFirstWait = counters.linkProgram.calls;
          }
          const start = performance.now();
          const value = fn.apply(this,args);
          count.calls++;
          count.ms += performance.now() - start;
          return value;
        };
      }
      window.frame = () => {
        const fn = callback;
        callback = undefined;
        const start = performance.now();
        fn(timestamp += 1000 / 60);
        return performance.now() - start;
      };
    });
    await page.goto('http://neolove.test/');
    await page.waitForFunction(() => window.readyForBenchmark());
    await page.evaluate(() => { for (let i=0;i<10;i++) window.frame(); });
    await page.keyboard.press(mode);
    const first = await page.evaluate(() => {
      const values = [];
      for (let i=0; i<4 && !window.shaderCounters.drawArrays.calls; i++) values.push(window.frame());
      return {ms: values.reduce((a,b)=>a+b,0), gl: window.shaderCounters};
    });
    const load = logs.find(m => m.startsWith("SHADER LOAD "));
    assert.ok(load, logs.join("\n"));
    assert.ok(first.gl.drawArrays.calls >= 60, JSON.stringify(first) + "\n" + logs.join("\n"));
    const warm = await page.evaluate(() => {
      const canvas = document.querySelector("canvas");
      const timings = [];
      for (let i=0;i<30;i++) timings.push(window.frame());
      timings.sort((a,b) => a-b);
      return { frame: canvas.toDataURL(), ms: (timings[14] + timings[15]) / 2 };
    });
    const hash = createHash("sha256").update(warm.frame).digest("hex");
    if (referenceFrames.has(mode)) {
      assert.equal(hash, referenceFrames.get(mode), `Frame differs in shader mode ${mode}`);
    } else {
      referenceFrames.set(mode, hash);
    }
    console.log(JSON.stringify({ dir, mode, driver, loadMs: Number(load.split(" ").at(-1)),
      first, warmMs: warm.ms, hash }));
  } finally { await page.close(); }
}

async function main() {
  const flags = process.argv.slice(2);
  const software = flags.includes("--software");
  const bundles = flags.filter((flag) => flag !== "--software");
  if (!bundles.length) throw new Error("Pass at least one exported dist/webasm directory");

  const graphics = software
    ? ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"]
    : ["--use-angle=vulkan", "--enable-features=Vulkan"];
  const referenceFrames = new Map();
  for (const dir of bundles) {
    const browser = await chromium.launch({
      args: ["--use-gl=angle", "--disable-gpu-shader-disk-cache", ...graphics],
      env: { ...process.env, __GL_SHADER_DISK_CACHE: "0" },
    });
    try {
      console.log("Chromium " + browser.version());
      for (const mode of ["1", "2"]) {
        await measure(browser, path.resolve(dir), mode, referenceFrames);
      }
    } finally {
      await browser.close();
    }
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
