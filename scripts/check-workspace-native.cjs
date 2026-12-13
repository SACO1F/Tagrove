// node scripts/check-workspace-native.cjs <exe> [directory of sample images]
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const fs = require("node:fs"),
  path = require("node:path"),
  assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const root = path.resolve(__dirname, "..");
const exe = path.resolve(process.argv[2]);
fs.mkdirSync(path.join(root, "qa"), { recursive: true });
const out = fs.mkdtempSync(path.join(root, "qa", "workspace-native-"));
const lib = path.join(out, "library");
const inputs = path.join(out, "materials");
const port = process.env.SHIQIAN_CDP_PORT || "9273";
const errors = [],
  records = [];
console.log(out);
fs.mkdirSync(inputs);
const images = process.argv[3]
  ? fs
      .readdirSync(process.argv[3])
      .filter((name) => /\.(png|jpe?g)$/i.test(name))
      .map((name) => path.join(process.argv[3], name))
  : [path.join(root, "public/icon.png")];
assert(images.length);
for (let i = 0; i < 12; i++) {
  const image = images[i % images.length];
  fs.copyFileSync(
    image,
    path.join(
      inputs,
      String(i + 1).padStart(2, "0") + " · " + path.basename(image),
    ),
  );
}
async function check() {
  execFileSync(process.execPath, ["scripts/launch-qa.cjs", exe], {
    cwd: root,
    timeout: 30000,
    windowsHide: true,
    env: { ...process.env, SHIQIAN_CDP_PORT: port, SHIQIAN_QA_DATA_DIR: lib },
  });
  const browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  const p = browser.contexts()[0].pages()[0];
  p.setDefaultTimeout(6000);
  p.on("pageerror", (error) => errors.push(String(error)));
  const api = (action, payload = {}) =>
    p.evaluate(
      ({ action, payload }) =>
        window.__TAURI_INTERNALS__.invoke("api", { action, payload }),
      { action, payload },
    );
  const set = (key, value) => api("settings.save", { key, value });
  const pause = (ms) => p.waitForTimeout(ms);
  const click = async (s) => {
    await p.locator(s).first().click();
    await pause(430);
  };
  const shot = async (name) => {
    await p.mouse.move(490, 16);
    await pause(450);
    await p.screenshot({ path: path.join(out, name + ".png") });
  };
  const webview = await p.context().newCDPSession(p);
  const resize = async (width, height) => {
    await webview.send("Emulation.setDeviceMetricsOverride", {
      width,
      height,
      deviceScaleFactor: 1,
      mobile: false,
    });
    await p.waitForFunction(
      ([w, h]) => innerWidth === w && innerHeight === h,
      [width, height],
    );
    await pause(500);
  };
  const view = async (n) => {
    await p.locator(".view-controls button").nth(n).click();
    await pause(450);
  };
  const layout = async (name) => {
    const rects = await p.evaluate(() => {
      const read = (s) => {
        const r = document.querySelector(s)?.getBoundingClientRect();
        return r && { x: r.x, y: r.y, right: r.right, bottom: r.bottom };
      };
      return {
        body: read(".content-body"),
        graph: read(".file-area .graph-keyboard-controls"),
        toolbar: read(".floating-batch-actions"),
        tag: read(".workspace-floating-actions .tag-fab"),
        list: read(".content-body:has(.file-list) .file-area"),
      };
    });
    records.push({ name, ...rects });
    const { body, graph, toolbar, tag, list } = rects;
    const overlaps = (a, b) =>
      a &&
      b &&
      a.right > b.x &&
      b.right > a.x &&
      a.bottom > b.y &&
      b.bottom > a.y;
    assert(tag && Math.abs(body.bottom - tag.bottom - 12) < 2, name + " tag");
    assert(
      !overlaps(graph, toolbar) &&
        !overlaps(graph, tag) &&
        !overlaps(toolbar, tag) &&
        !overlaps(list, tag) &&
        !overlaps(list, toolbar),
      name + " overlap",
    );
    if (graph)
      assert(Math.abs(body.bottom - graph.bottom - 12) < 2, name + " graph");
    if (toolbar && list)
      assert(Math.abs(body.bottom - toolbar.bottom - 12) < 2, name + " batch");
    return rects;
  };
  let isolated = false;
  try {
    await p.locator("#workspace-sidebar").waitFor();
    const boot = await api("bootstrap");
    assert.equal(path.resolve(boot.dataPath), lib);
    isolated = true;
    for (const [key, value] of Object.entries({
      closeAction: "exit",
      theme: "light",
      language: "zh-CN",
      previewPreload: false,
      folderAutoTagging: false,
      views: { all: "list" },
    }))
      await set(key, value);
    await p.evaluate(
      (k) => localStorage.setItem("shiqian-onboarding:v1:" + k, "done"),
      boot.dataPath,
    );
    await api("import", { paths: [inputs], recursive: true });
    const query = async () =>
      (await api("query", { scope: "all", text: "", offset: 0, limit: 100 }))
        .files;
    for (let n = 0; n < 60 && (await query()).length < 12; n++)
      await pause(200);
    const files = await query();
    assert.equal(files.length, 12);
    for (const [i, name] of [
      "立面研究",
      "材料样板",
      "项目参考",
      "空间尺度",
    ].entries()) {
      const tag = await api("tag.create", { name });
      await api("annotation.apply", {
        tagId: tag.id,
        ids: files.slice(i * 2, i * 2 + 3).map((f) => f.id),
      });
    }
    const target = files[2],
      unfiled = files[10];
    const card = (f) => '[data-file-id="' + f.id + '"]';
    const graphTarget = (f) =>
      '.graph-material[aria-pressed=true][aria-label="' + f.name + '"]';
    await p.reload();
    await p.bringToFront();
    await p.locator(card(target)).first().waitFor();
    await pause(700);
    await layout("list-empty");
    await click(card(target));
    assert.equal(await p.locator(".file-list .selection-check").count(), 0);
    assert.equal(await p.locator(".file-list[aria-selected=true]").count(), 1);
    assert.equal(await p.locator(".floating-batch-actions button").count(), 4);
    await layout("list-selected");
    await shot("list-selected");
    await view(2);
    await p.locator(graphTarget(target)).waitFor();
    await pause(1300);
    assert.equal(
      await p.locator(".graph-group-node[data-expanded=true]").count(),
      1,
    );
    await layout("graph-selected");
    await shot("graph-selected");
    const first = await p
      .locator(".graph-group-node[data-expanded=true] [role=button]")
      .first();
    await first.press("Enter");
    await pause(780);
    assert.equal(
      await p.locator(".graph-group-node[data-expanded=true]").count(),
      0,
    );
    await p.keyboard.press("Escape");
    await pause(500);
    const before = await layout("graph-clear");
    await click(".graph-group-node [role=button]");
    await pause(900);
    await click(".graph-material");
    await pause(750);
    const after = await layout("graph-reopened");
    assert.equal(before.graph.y, after.graph.y);
    await resize(960, 640);
    await layout("graph-compact");
    await shot("graph-compact");
    await resize(1360, 870);
    await p.keyboard.press("Escape");
    await pause(450);
    for (const index of [0, 3, 4]) {
      await view(index);
      await click(card(target));
      await pause(450);
      if (index === 4) await shot("calendar-detail");
      await view(2);
      await p.locator(graphTarget(target)).waitFor();
      await pause(600);
      await p.keyboard.press("Escape");
      await pause(450);
    }
    await view(1);
    await click(card(unfiled));
    await view(2);
    await p.locator(graphTarget(unfiled)).waitFor();
    await pause(850);
    assert.equal(
      (await query()).find((f) => f.id === unfiled.id).tags.length,
      0,
    );
    await click('[aria-label="新建项目"]');
    const name = p.locator(".project-create input"),
      goal = p.locator(".project-create textarea"),
      submit = p.locator(".project-create [type=submit]");
    await name.waitFor();
    assert(await submit.isDisabled());
    await name.fill("测".repeat(121));
    assert(await submit.isDisabled());
    await name.fill("江畔建筑调研");
    await goal.fill("梳理沿江公共空间的立面材料、步行尺度与采光变化。");
    const checkComposer = async (key, preview) => {
      const box = await p
        .locator(".projects-layout.is-creating")
        .evaluate((host) => {
          const rect = (s) => host.querySelector(s).getBoundingClientRect();
          const area = host.getBoundingClientRect(),
            form = rect(".project-create");
          return {
            width: area.width,
            input: rect(".project-fields input").width,
            offset:
              Math.abs(form.left + form.right - area.left - area.right) / 2,
            preview: rect(".project-sketch").width > 0,
            fits: form.left >= area.left && form.right <= area.right,
          };
        });
      records.push({ key, ...box });
      await shot(key);
      assert(
        box.offset < 10 &&
          box.input > 320 &&
          box.fits &&
          box.preview === preview,
        JSON.stringify(box),
      );
    };
    await checkComposer("new-project", true);
    assert(await submit.isEnabled());
    await resize(960, 640);
    await checkComposer("new-project-compact", false);
    await submit.click();
    await p.locator(".project-create").waitFor({ state: "hidden" });
    await pause(750);
    const created = (await api("projects.list", { limit: 100, offset: 0 }))
      .projects;
    assert.equal(created.length, 1);
    assert.equal(created[0].name, "江畔建筑调研");
    assert(created[0].goal.includes("采光"));
    await resize(1360, 870);
    await click('[aria-label="新建项目"]');
    await name.fill("临时草稿");
    await checkComposer("new-project-switcher", true);
    await click(".project-create [type=button]");
    assert.equal((await api("projects.list", {})).projects.length, 1);
    assert.deepEqual(errors, []);
    console.log(
      "PASS list, fixed graph controls, four view handoffs, unfiled fallback, calendar, project validation/create/cancel",
    );
  } catch (e) {
    await shot("failure").catch(() => {});
    throw e;
  } finally {
    fs.writeFileSync(
      path.join(out, "geometry.json"),
      JSON.stringify({ records, errors }, null, 2),
    );
    if (isolated) await api("main.close").catch(() => {});
    await browser.close();
  }
}
check().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
