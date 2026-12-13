// Run with node scripts/check-floating-actions.cjs <exe> and PLAYWRIGHT_MODULE set.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");

async function check() {
  const exe = path.resolve(process.argv[2]);
  const root = path.resolve(__dirname, "..");
  fs.mkdirSync(path.join(root, "qa"), { recursive: true });
  const out = fs.mkdtempSync(path.join(root, "qa", "floating-actions-"));
  const lib = path.join(out, "library");
  const port = process.env.SHIQIAN_CDP_PORT || "9268";
  console.log(out);
  execFileSync(process.execPath, ["scripts/launch-qa.cjs", exe], {
    cwd: root,
    windowsHide: true,
    env: { ...process.env, SHIQIAN_CDP_PORT: port, SHIQIAN_QA_DATA_DIR: lib },
  });
  const browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  const ctx = browser.contexts()[0];
  const main = ctx.pages().find((page) => !page.url().includes("floating"));
  const api = (action, payload = {}) =>
    main.evaluate(
      ({ action, payload }) =>
        window.__TAURI_INTERNALS__.invoke("api", { action, payload }),
      { action, payload },
    );
  const set = (key, value) => api("settings.save", { key, value });
  let isolated = false;
  try {
    await main.locator("#workspace-sidebar").waitFor();
    assert.equal(path.resolve((await api("bootstrap")).dataPath), lib);
    isolated = true;
    await set("closeAction", "exit");
    await set("language", "zh-CN");
    await set("theme", "light");
    const ids = [];
    for (let i = 1; i <= 14; i++) {
      ids.push(
        (await api("tag.create", { name: i === 8 ? "待讨论" : "样本 " + i }))
          .id,
      );
    }
    await api("floating.save", { ids });
    // The page can be created before floating.open returns, still at about:blank.
    const [f] = await Promise.all([
      ctx.waitForEvent("page"),
      api("floating.open"),
    ]);
    await f.waitForURL(/floating/);
    f.setDefaultTimeout(5000);
    const errors = [];
    f.on("pageerror", (error) => errors.push(String(error)));
    const chip = f.locator(".palette-tag").filter({ hasText: "待讨论" });
    const add = f.locator(".glass-add");
    const list = f.locator(".palette-chips");
    await chip.waitFor();
    await f.bringToFront();
    await f.mouse.move(10, 10);
    await f.screenshot({
      path: path.join(out, "light.png"),
      animations: "disabled",
    });
    // Check before Playwright can automatically scroll an obscured tag into view.
    assert(
      await chip.evaluate((el) => {
        const r = el.getBoundingClientRect();
        return el.contains(
          document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2),
        );
      }),
      "The initial center of 待讨论 is obstructed",
    );
    await chip.click();
    assert.equal(await chip.getAttribute("aria-pressed"), "true");
    assert(await f.locator(".floating-choose").isEnabled());
    await add.click();
    await f.locator(".float-editor input").fill("新增标签验证");
    await f.locator(".float-editor .primary").click();
    await f
      .locator(".palette-tag")
      .filter({ hasText: "新增标签验证" })
      .waitFor();
    const results = [];
    for (const [language, theme] of [
      ["zh-CN", "light"],
      ["en", "dark"],
    ]) {
      await set("language", language);
      await set("theme", theme);
      await f.waitForFunction(
        ([lang, mode]) =>
          document.documentElement.lang === lang &&
          document.documentElement.dataset.theme === mode,
        [language, theme],
      );
      for (const size of [12, 13, 16]) {
        await set("uiFontSize", size);
        await f.waitForFunction(
          (n) =>
            Math.abs(
              parseFloat(getComputedStyle(document.documentElement).fontSize) -
                n,
            ) < 0.1,
          size,
        );
        for (const [width, height] of [
          [280, 320],
          [340, 460],
          [520, 420],
          [640, 700],
        ]) {
          await f.evaluate(
            ({ width, height }) =>
              window.__TAURI_INTERNALS__.invoke("plugin:window|set_size", {
                label: "floating",
                value: { Logical: { width, height } },
              }),
            { width, height },
          );
          await f.waitForFunction(
            ([w, h]) => innerWidth === w && innerHeight === h,
            [width, height],
          );
          await list.evaluate((el) => (el.scrollTop = 0));
          await f.mouse.move(10, 10);
          const geometry = await f.evaluate(() => {
            const box = (s) =>
              document.querySelector(s).getBoundingClientRect();
            const list = box(".palette-chips"),
              add = box(".glass-add"),
              choose = box(".floating-choose");
            const buttons = [
              ...document.querySelectorAll(".floating-assist button"),
            ];
            return {
              listHeight: list.height,
              clear:
                list.bottom <= Math.min(add.top, choose.top) &&
                choose.right <= add.left &&
                add.right <= innerWidth &&
                add.bottom <= innerHeight,
              fits: buttons.every(
                (b) =>
                  b.scrollWidth <= b.clientWidth + 1 &&
                  b.scrollHeight <= b.clientHeight + 1,
              ),
              reachable: buttons.every((b) => {
                const r = b.getBoundingClientRect();
                return b.contains(
                  document.elementFromPoint(
                    r.x + r.width / 2,
                    r.y + r.height / 2,
                  ),
                );
              }),
            };
          });
          const sample = { language, theme, size, width, height, ...geometry };
          assert(
            geometry.clear &&
              geometry.fits &&
              geometry.reachable &&
              geometry.listHeight >= 43,
            JSON.stringify(sample),
          );
          if (size === 16 && width === 280)
            await f.screenshot({
              path: path.join(out, theme + "-min.png"),
              animations: "disabled",
            });
          await list.evaluate((el) => (el.scrollTop = el.scrollHeight));
          const last = f.locator(".palette-tag").last();
          assert(
            await last.evaluate((el) => {
              const r = el.getBoundingClientRect();
              return el.contains(
                document.elementFromPoint(
                  r.x + r.width / 2,
                  r.y + r.height / 2,
                ),
              );
            }),
            JSON.stringify(sample),
          );
          results.push(sample);
        }
      }
    }
    assert.deepEqual(errors, []);
    fs.writeFileSync(
      path.join(out, "results.json"),
      JSON.stringify(results, null, 2),
    );
    console.log("PASS", results.length, "layouts, tag selection and creation");
  } finally {
    if (isolated) await api("main.close").catch(() => {});
    await browser.close();
  }
}
check().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
