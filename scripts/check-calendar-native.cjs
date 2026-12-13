// node scripts/check-calendar-native.cjs <exe> [directory of sample images]
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const fs = require("node:fs"),
  path = require("node:path");
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const root = path.resolve(__dirname, "..");
const exe = path.resolve(process.argv[2]);
const source = process.argv[3];
fs.mkdirSync(path.join(root, "qa"), { recursive: true });
const out = fs.mkdtempSync(path.join(root, "qa", "calendar-native-"));
console.log(out);
const lib = path.join(out, "library"),
  inputs = path.join(out, "archive");
const port = process.env.SHIQIAN_CDP_PORT || "9271";
const errors = [],
  samples = [];
const images = source
  ? fs
      .readdirSync(source)
      .filter((n) => /\.(png|jpe?g)$/i.test(n))
      .map((n) => path.join(source, n))
  : [path.join(root, "public/icon.png")];
assert(images.length);
fs.mkdirSync(inputs);
const dates = [
  1, 3, 3, 5, 9, 9, 10, 10, 10, 10, 10, 10, 12, 12, 16, 18, 21, 24, 29, 31,
];
for (const [i, day] of dates.entries()) {
  const src = images[i % images.length];
  const filename = path.join(
    inputs,
    String(i + 1).padStart(2, "0") + " · " + path.basename(src),
  );
  fs.copyFileSync(src, filename);
  const stamp = new Date(2026, 11, day, 12, 30, i);
  fs.utimesSync(filename, stamp, stamp);
}
async function run() {
  execFileSync(process.execPath, ["scripts/launch-qa.cjs", exe], {
    cwd: root,
    windowsHide: true,
    timeout: 30000,
    env: { ...process.env, SHIQIAN_CDP_PORT: port, SHIQIAN_QA_DATA_DIR: lib },
  });
  const browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  const p = browser
    .contexts()[0]
    .pages()
    .find((p) => !p.url().includes("floating"));
  p.setDefaultTimeout(6500);
  p.on("pageerror", (e) => errors.push(String(e)));
  const api = (action, payload = {}) =>
    p.evaluate(
      ({ action, payload }) =>
        window.__TAURI_INTERNALS__.invoke("api", { action, payload }),
      { action, payload },
    );
  const set = (key, value) => api("settings.save", { key, value });
  const click = async (locator) => {
    await locator.click();
    await p.waitForTimeout(320);
  };
  const shot = async (key) => {
    await p.mouse.move(480, 18);
    await p.waitForTimeout(500);
    await p.screenshot({ path: path.join(out, key + ".png") });
  };
  const view = p.locator(".view-controls button").nth(4);
  const rows = p.locator(".calendar-file");
  const day = (n) => p.locator(".calendar-grid button").nth(n - 1);
  const selectedDay = () =>
    p.locator(".calendar-grid [aria-pressed=true] .calendar-num").innerText();
  const readAll = async () =>
    (
      await api("query", { scope: "all", text: "", offset: 0, limit: 100 })
    ).files.map((f) => [f.id, f.version, f.modified, f.added]);
  const checkLayout = async (key) => {
    const result = await p.evaluate(() => {
      const get = (sel) => document.querySelector(sel);
      const panel = get(".material-calendar");
      const rect = (sel) => get(sel).getBoundingClientRect();
      const title = rect(".calendar-title"),
        nav = rect(".calendar-nav"),
        controls = rect(".view-controls");
      const toolbar = rect(".workspace-floating-actions");
      const layout = get(".workspace-file-column");
      return {
        width: innerWidth,
        height: innerHeight,
        body: layout.clientWidth,
        noOverlap: nav.top >= title.bottom - 1 || nav.left >= title.right - 1,
        fits:
          panel.scrollWidth <= panel.clientWidth + 1 &&
          controls.right <= layout.getBoundingClientRect().right + 1,
        unblocked: panel.getBoundingClientRect().bottom <= toolbar.top + 1,
      };
    });
    samples.push({ key, ...result });
    console.log(key, result);
    assert(
      result.noOverlap && result.fits && result.unblocked,
      key + " layout",
    );
  };
  const webview = await p.context().newCDPSession(p);
  const resize = async (width, height) => {
    await webview.send("Emulation.setDeviceMetricsOverride", {
      width, height, deviceScaleFactor: 1, mobile: false,
    });
    await p.waitForFunction(
      ([w, h]) => innerWidth === w && innerHeight === h,
      [width, height],
    );
    await p.waitForTimeout(360);
  };
  let isolated = false;
  try {
    await p.locator("#workspace-sidebar").waitFor();
    const boot = await api("bootstrap");
    assert.equal(path.resolve(boot.dataPath), lib);
    isolated = true;
    await set("closeAction", "exit");
    await p.evaluate(
      (key) => localStorage.setItem("shiqian-onboarding:v1:" + key, "done"),
      boot.dataPath,
    );
    for (const [k, v] of Object.entries({
      language: "zh-CN",
      theme: "light",
      previewPreload: false,
      folderAutoTagging: false,
      views: { all: "grid" },
    }))
      await set(k, v);
    await p.reload();
    await p.bringToFront();
    await click(view);
    await p.locator(".empty-state").waitFor();
    await api("import", { paths: [inputs], recursive: true });
    for (let n = 0; n < 60 && (await readAll()).length < dates.length; n++)
      await p.waitForTimeout(200);
    const before = await readAll();
    assert.equal(before.length, dates.length);
    assert.equal((await api("bootstrap")).settings.views.all, "calendar");
    await p.reload();
    await rows.first().waitFor();
    assert.equal(await rows.count(), dates.length);
    const modified = p.locator(".calendar-switch button").last();
    await click(modified);
    await click(day(10));
    assert.equal(await rows.count(), 6);
    await shot("calendar");
    await checkLayout("desktop");
    await day(10).focus();
    await p.keyboard.press("ArrowRight");
    assert.equal(await selectedDay(), "11");
    await p.locator(".calendar-empty").waitFor();
    await p.keyboard.press("ArrowLeft");
    assert.equal(await selectedDay(), "10");
    await click(p.locator(".calendar-nav button").last());
    assert.equal(await p.locator(".calendar-title span").innerText(), "2027");
    await click(p.locator(".calendar-nav button").first());
    assert.equal(await selectedDay(), "31");
    await click(p.locator(".calendar-nav button").nth(1));
    assert.equal(await selectedDay(), String(new Date().getDate()));
    await p.locator(".calendar-title select").selectOption(
      String(new Date(2026, 11, 1, 12).getTime()),
    );
    await click(day(10));
    await click(rows.first());
    await p.waitForTimeout(350);
    await shot("calendar-inspector");
    await checkLayout("inspector");
    await rows.first().focus();
    await p.keyboard.press("Space");
    await p.locator(".quick-content-reader,.quick-preview").first().waitFor();
    await p.keyboard.press("Escape");
    await p.waitForTimeout(350);
    await p.keyboard.press("Escape");
    await p.waitForTimeout(350);
    await click(rows.first());
    await rows.nth(2).click({ modifiers: ["Shift"] });
    assert.equal(await p.locator(".calendar-file.is-selected").count(), 3);
    await p.keyboard.press("Escape");
    await p.waitForTimeout(360);
    await click(p.locator(".view-controls button").first());
    await p.locator(".masonry-card").first().waitFor();
    await click(view);
    assert.equal(await selectedDay(), "10");
    await click(p.locator(".filter-button"));
    await p.locator(".filter-inspector").waitFor();
    await checkLayout("filters");
    await click(p.locator(".filter-inspector-heading button").first());
    await p.evaluate(() => {
      const buttons = document.querySelectorAll(".view-controls button");
      for (let n = 0; n < 12; n++) {
        buttons[n % 4].click();
        buttons[4].click();
      }
    });
    await p.waitForTimeout(650);
    assert.equal(await selectedDay(), "10");
    assert.deepEqual(await readAll(), before);
    await set("theme", "dark");
    await set("language", "en");
    await set("uiFontSize", 16);
    await p.reload();
    await rows.first().waitFor();
    await click(modified);
    await click(day(10));
    await shot("calendar-dark");
    await checkLayout("dark");
    for (const [w, h] of [
      [960, 640],
      [1120, 750],
      [1360, 870],
    ]) {
      await resize(w, h);
      await checkLayout(w + "px");
      if (w === 960) {
        await shot("calendar-small");
        await click(rows.first());
        await p.waitForTimeout(380);
        await shot("calendar-small-inspector");
        await checkLayout("small-inspector");
        await p.keyboard.press("Escape");
        await p.waitForTimeout(380);
      }
    }
    const more = path.join(out, "more");
    fs.mkdirSync(more);
    for (let n = 0; n < 105; n++)
      fs.writeFileSync(
        path.join(more, "note-" + n + ".md"),
        "Calendar sample " + n,
      );
    await api("import", { paths: [more], recursive: true });
    for (let n = 0; n < 80; n++) {
      if (
        (await api("query", { scope: "all", text: "", offset: 0, limit: 100 }))
          .total === 125
      )
        break;
      await p.waitForTimeout(250);
    }
    await p.reload();
    await click(p.locator(".calendar-controls .calendar-more"));
    await p.waitForFunction(() =>
      document
        .querySelector(".calendar-loaded")
        ?.innerText.includes("125 / 125"),
    );
    for (let i = 0; i < 3; i++)
      await click(p.locator(".calendar-scroll .calendar-more"));
    assert.equal(await rows.count(), 125);
    assert.deepEqual(errors, []);
    console.log(
      "PASS calendar, keyboard, preview, Shift range, reload, 24 rapid switches, 125 files, resize, isolated data",
    );
  } catch (e) {
    await shot("failure").catch(() => {});
    throw e;
  } finally {
    fs.writeFileSync(
      path.join(out, "results.json"),
      JSON.stringify({ samples, errors }, null, 2),
    );
    if (isolated) await api("main.close").catch(() => {});
    await browser.close();
  }
}
run().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
