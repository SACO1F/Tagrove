// Generates a portable reference from the approved build. No Tauri process is started.
import { strict as assert } from "node:assert";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, relative, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import postcss from "postcss";
import { accentColors, DEFAULT_ACCENT_COLOR } from "../accents.ts";

const here = dirname(fileURLToPath(import.meta.url));
const design = dirname(here);
const project = resolve(design, "../..");
const read = (file) => readFileSync(file, "utf8").replaceAll("\r\n", "\n");
const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");
const baseline = JSON.parse(read(join(design, "archive.json")));
// Keep the approved reference immutable. The candidate shares its tokens and scenes.
const stable = process.argv.includes("--stable-toolbar");
const toolbar = stable || process.argv.includes("--fixed-toolbar");
const narrow = toolbar || process.argv.includes("--narrow-header");
const reading = narrow || process.argv.includes("--facing-reading");
const facing = reading || process.argv.includes("--facing-preview");
const header = facing || process.argv.includes("--header-segments");
const workspace = header || process.argv.includes("--workspace");
const calendar = workspace || process.argv.includes("--calendar");
const patch =
  calendar || process.argv.includes("--palette-fix")
    ? JSON.parse(
        read(
          join(
            design,
            stable
              ? "stable-toolbar.json"
              : toolbar
              ? "fixed-toolbar.json"
              : narrow
              ? "narrow-header.json"
              : reading
              ? "facing-reading.json"
              : facing
              ? "facing-preview.json"
              : header
              ? "header-segments.json"
              : workspace
              ? "workspace.json"
              : calendar
                ? "calendar.json"
                : "palette-fix.json",
          ),
        ),
      )
    : null;
const archive = patch
  ? {
      ...baseline,
      ...patch,
      screens: {
        ...baseline.screens,
        palette: [
          "独立标签浮窗",
          "标签列表独立滚动，选择文件标注和添加标签并排放在底部操作栏。",
        ],
        ...(calendar && {
          calendar: [
            "资料日历",
            "按加入时间或修改时间浏览，选择日期查看当天资料。",
          ],
          "calendar-dark": [
            "资料日历 · 英文深色",
            "检查月份、缩略图和选中日期在深色主题下的对比度。",
          ],
          "calendar-inspector": [
            "日历与详情",
            "选择资料后保留日期和当日资料区。",
          ],
          "calendar-small": [
            "资料日历 · 小窗口",
            "小窗口减少缩略图，保留有资料日期的标记。",
          ],
          "calendar-small-inspector": [
            "日历与详情 · 窄栏",
            "详情展开后改为上下排列，操作栏下方独立留白。",
          ],
        }),
        ...(workspace && {
          list: ["资料列表", "添加标签常驻右下角，滚动区域为底部操作留白。"],
          "list-selected": ["列表选中态", "整行强调，缩略图不再叠加复选框。"],
          "graph-selected": [
            "图谱定位",
            "从其他视图带入当前文件，展开对应分组并高亮文件。",
          ],
          "graph-compact": ["图谱窄栏", "相机控制固定左下角，批量操作避让。"],
          "calendar-detail": [
            "当日资料",
            "日期使用齐线等宽数字，资料数量靠右对齐。",
          ],
          "new-project": ["新建项目", "填写名称与可选目标，右侧预览项目节点。"],
          "new-project-compact": [
            "新建项目 · 窄栏",
            "隐藏示意图并优先保留表单。",
          ],
          "new-project-switcher": ["已有项目", "顶部保留项目选择与刷新入口。"],
        }),
      },
    }
  : baseline;
if (header) archive.screens = {
  segments: ["详情标签", "单个滑块在内容、标注和信息之间连续移动。"],
  "calendar-segments": ["日期依据", "日历沿用共享分段控件，标题与计数保持字号。"],
};
if (facing) archive.screens = {
  "facing-pages": ["对页预览", "按需读取图片与文档预览，不依赖缩略图是否预先缓存。"],
  "shared-tag": ["继续探索", "统一下拉选择器，关闭菜单后方向键继续翻阅。"],
};
if (reading) archive.screens = {
  "tag-rename": ["标签重命名", "统一名称按钮尺寸与编辑状态。"],
  header: ["窄栏标题", "标题与资料数量保留相对位置，底部状态栏移除。"],
  "image-reader": ["图片阅读", "滚动与 Ctrl 滚轮缩放，无额外工具栏。"],
  "pdf-reader": ["PDF 阅读", "复用连续阅读器，隐藏顶部工具栏。"],
};
if (narrow) archive.screens = {
  "header-240": ["240 px 工作栏", "标题与计数保持纵向位置，搜索移至计数右侧。"],
  "header-428": ["428 px 工作栏", "标题组禁止换行。"],
};
if (toolbar) archive.screens = {
  "toolbar-13-960-End": ["默认字号 · 最小工作区", "两行保持单行，详情栏扩张受工作区最小宽度约束。"],
  "toolbar-16-960-End": ["大字号 · 最小窗口", "预留更大的工作区，所有按钮保持横向。"],
};
if (stable) archive.screens = {
  "boundary-899": ["899 px 工作区", "数量紧随标题，筛选在第二行左侧。"],
  "boundary-901": ["901 px 工作区", "跨越原断点时两侧边距和按钮尺寸保持一致。"],
};
const release = join(project, archive.directory);
const out = release + "-design";
const checking = process.argv.includes("--check");
const supplied = process.argv.indexOf("--dist");
const dist =
  supplied > -1 ? resolve(process.argv[supplied + 1]) : join(project, "dist");

function verifyRelease() {
  const manifest = readFileSync(join(release, "SHA256SUMS.txt"));
  assert.equal(
    sha(manifest),
    archive.checksumsSha256,
    "Archive checksum list changed",
  );
  const files = new Map();
  for (const line of manifest.toString().trimEnd().split(/\r?\n/)) {
    const [sum, name] = line.split("  ");
    assert.equal(sha(readFileSync(join(release, name))), sum, name);
    files.set(name, sum);
  }
  assert.equal(
    files.get(archive.executable),
    archive.sha256,
    "Wrong desktop build",
  );
  assert.deepEqual(
    [...files.keys()].filter((n) => n.startsWith("screenshots/")).sort(),
    Object.keys(archive.screens)
      .map((id) => "screenshots/" + id + ".png")
      .sort(),
  );
  console.log(
    "Archive verified:",
    files.size,
    "files including",
    archive.executable,
  );
}

// Sort portable relative names and include both names and hashes in the fingerprint.
function verifyFrontend() {
  const assets = readdirSync(dist, { recursive: true, withFileTypes: true })
    .filter((f) => f.isFile())
    .map((f) =>
      relative(dist, join(f.parentPath, f.name)).replaceAll("\\", "/"),
    )
    .sort();
  const fingerprint = sha(
    assets
      .map((n) => n + "\0" + sha(readFileSync(join(dist, n))) + "\n")
      .join(""),
  );
  assert.equal(
    fingerprint,
    archive.frontendSha256,
    "Frontend differs from the final Archive build",
  );
  console.log("Frontend verified:", assets.length, "files");
}

verifyRelease();
verifyFrontend();
const styles = Object.fromEntries(
  [
    "tokens",
    "themes",
    "tag-colors",
    "controls",
    "workspace",
    "surfaces",
    "motion",
  ].map((file) => [file, read(join(design, file + ".css"))]),
);
// A previous dist can still match even if a source palette has since been edited.
assert.equal(
  sha(JSON.stringify([styles, DEFAULT_ACCENT_COLOR, accentColors])),
  archive.designSha256,
  "The design sources no longer match this Archive reference",
);
function declarations(sheet) {
  const groups = {};
  postcss.parse(styles[sheet]).walkRules((rule) => {
    rule.walkDecls(/^--/, (decl) => {
      const vars = (groups[rule.selector] ??= {});
      assert(!(decl.prop in vars), "Duplicate variable " + decl.prop);
      vars[decl.prop] = decl.value;
    });
  });
  return groups;
}
const { screens, ...version } = archive;
const tokens = {
  version,
  base: declarations("tokens")[":root"],
  themes: declarations("themes"),
  defaultAccent: DEFAULT_ACCENT_COLOR,
  accents: accentColors,
  tags: declarations("tag-colors"),
};
assert(tokens.base["--type-control"] && tokens.base["--font-ui"]);
const light = tokens.themes[":root"],
  dark = tokens.themes[':root[data-theme="dark"]'];
for (const [name, colors] of Object.entries(accentColors)) {
  assert(
    /^#[a-f0-9]{6}$/i.test(colors.light) && /^#[a-f0-9]{6}$/i.test(colors.dark),
    name,
  );
}
assert.equal(Object.keys(accentColors).length, 12);
for (const [theme, mode] of [
  [light, "light"],
  [dark, "dark"],
]) {
  assert(
    theme["--accent"].includes(accentColors[DEFAULT_ACCENT_COLOR][mode]),
    "Default accent mismatch",
  );
}
const png = (file) =>
  "data:image/png;base64," + readFileSync(file).toString("base64");
const shots = Object.entries(screens).map(([id, [title, caption]]) => ({
  id,
  title,
  caption,
  src: png(join(release, "screenshots", id + ".png")),
}));
const include = {
  icon: png(join(project, "src-tauri/icons/64x64.png")),
  css: [
    styles.tokens,
    styles.themes,
    styles["tag-colors"],
    styles.controls,
    read(join(here, "catalog.css")),
  ].join("\n"),
  data: JSON.stringify({ tokens, shots }).replaceAll("<", "\\u003c"),
  js: read(join(here, "catalog.js")),
};
const template = read(join(here, "template.html"));
const html = (
  patch
    ? template.replaceAll(
        "定稿",
        workspace ? "工作区版" : calendar ? "日历版" : "修复版",
      )
    : template
).replace(/<!-- inject:(\w+) -->/g, (_, id) => include[id]);
assert(!html.includes("<!-- inject:") && html.includes(shots[0].src));
const artifacts = {
  "index.html": html,
  "tokens.json": JSON.stringify(tokens, null, 2) + "\n",
};
artifacts["SHA256SUMS.txt"] = Object.entries(artifacts)
  .map(([name, content]) => sha(content) + "  " + name + "\n")
  .join("");
if (!checking) mkdirSync(out, { recursive: true });
for (const [name, content] of Object.entries(artifacts)) {
  const target = join(out, name);
  if (checking)
    assert(sha(readFileSync(target)) === sha(content), name + " is stale");
  else writeFileSync(target, content);
}
console.log(checking ? "Verified" : "Generated", out);
