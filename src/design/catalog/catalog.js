const $ = (s) => document.querySelector(s);
const root = document.documentElement;
const { tokens, shots } = JSON.parse($("#data").textContent);
const { base, version, accents, defaultAccent, tags } = tokens;
const prop = (name) => getComputedStyle(root).getPropertyValue(name).trim();
function add(parent, tag, label, cls) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (label) node.textContent = label;
  parent.append(node);
  return node;
}
function picture(shot) {
  const image = new Image();
  image.alt = shot.title;
  image.src = shot.src;
  return image;
}
let toast;
async function copy(str) {
  try {
    await navigator.clipboard.writeText(str);
    clearTimeout(toast);
    $("#message").textContent =
      "已复制 " + (str === version.sha256 ? "SHA256" : str);
    $("#message").hidden = false;
    toast = setTimeout(() => ($("#message").hidden = true), 1800);
  } catch {
    window.prompt("请手动复制", str);
  }
}

$("#name").textContent = version.name;
$("#version").textContent = "v" + version.version + "    /    " + version.date;
$("#status").textContent = version.status;
$("#hash").textContent = version.sha256;
$("#exe").textContent = version.executable;
$("#digest").onclick = () => copy(version.sha256);

const names = {
  "--surface-canvas": "工作底色",
  "--surface-sidebar": "侧栏",
  "--surface-panel": "面板",
  "--surface-art": "预览衬底",
  "--surface-hover": "悬停",
  "--border-default": "分隔线",
  "--text-primary": "正文",
  "--text-secondary": "辅助信息",
  "--accent": "当前强调色",
  "--detail-warm": "对页与待整理",
  "--success": "已整理",
  "--danger": "危险操作",
};
const captions = [
  "节点图纸",
  "材料做法",
  "建筑外墙",
  "项目参考",
  "待讨论",
  "灵感",
];
const typeLabels = [
  "辅助说明",
  "操作文字",
  "文件名称",
  "面板标题",
  "设置分区",
  "全部资料",
  "建筑外墙",
];
const motionLabels = {
  press: "按下",
  hover: "悬停",
  enter: "进入",
  panel: "面板",
  turn: "翻页",
};

for (const [id, color] of Object.entries(accents)) {
  $("#accent").add(new Option(color.name.replace("（默认）", ""), id));
  const button = add($("#accents"), "button");
  button.dataset.color = id;
  button.onclick = () => {
    $("#accent").value = id;
    paint();
  };
  add(button, "i");
  add(button, "span", color.name);
  add(button, "code");
}
$("#accent").value = defaultAccent;
for (const [name, label] of Object.entries(names)) {
  const button = add($("#surfaces"), "button");
  button.onclick = () => copy(name);
  button.dataset.token = name;
  add(button, "i").style.background = "var(" + name + ")";
  add(button, "span", label);
  add(button, "code");
  add(button, "small", name);
}
Object.keys(tags)
  .filter((s) => s.startsWith(".tone-"))
  .forEach((s, i) => {
    add($("#tones"), "span", captions[i], "tag-color " + s.slice(1)).title = s;
  });
for (const [name, label] of [
  ["control-shadow", "控件"],
  ["shadow-lift", "悬浮操作"],
  ["shadow", "弹出层"],
]) {
  const el = add($("#depth"), "div", label);
  el.style.boxShadow = "var(--" + name + ")";
  add(el, "code", "--" + name);
}
function list(prefix) {
  return Object.keys(base).filter((n) => n.startsWith("--" + prefix));
}
for (const [i, key] of list("font-").entries()) {
  const el = add($("#faces"), "div");
  add(el, "code", key);
  add(
    el,
    "strong",
    ["资料与阅读", "幕墙分缝研究", "09 / 24   1,280 px"][i],
  ).style.fontFamily = "var(" + key + ")";
  add(el, "small", base[key].split(",")[0].replaceAll('"', ""));
}
for (const [i, key] of list("type-").entries()) {
  const el = add($("#scale"), "div");
  add(el, "code", key);
  const text = add(el, "span", typeLabels[i]);
  text.style.fontSize = "var(" + key + ")";
  if (i > 2) text.style.fontWeight = "var(--weight-strong)";
  if (key === "--type-display") text.style.fontFamily = "var(--font-editorial)";
  add(el, "code");
}
for (const key of [...list("space-"), ...list("radius-"), "--tap"]) {
  const spacing = key.startsWith("--space-");
  const row = add($(spacing ? "#spaces" : "#radii"), "div");
  add(row, "code", key);
  const bar = add(row, "i");
  if (spacing) bar.style.width = base[key];
  else if (key === "--tap") {
    bar.style.height = bar.style.width = base[key];
    bar.className = "target";
  } else bar.style.borderTopRightRadius = base[key];
  add(row, "code", base[key]);
}

function paint() {
  const id = $("#accent").value;
  const mode = root.dataset.theme;
  root.dataset.accent = id;
  for (const m of ["light", "dark"])
    root.style.setProperty("--accent-" + m, accents[id][m]);
  root.style.fontSize = $("#size").value + "px";
  $("#theme").textContent = mode === "light" ? "☾ 深色" : "☼ 浅色";
  for (const el of $("#accents").children) {
    const color = accents[el.dataset.color][mode];
    el.setAttribute("aria-pressed", String(el.dataset.color === id));
    el.querySelector("i").style.background = color;
    el.querySelector("code").textContent = color.toUpperCase();
  }
  for (const el of $("#surfaces").children)
    el.querySelector("code").textContent = prop(el.dataset.token).toUpperCase();
  for (const el of $("#scale").children)
    el.lastChild.textContent =
      Number.parseFloat(
        getComputedStyle(el.querySelector("span")).fontSize,
      ).toFixed(1) + " px";
  const cover = shots.find(
    (s) => s.id === (mode === "light" ? "facing-pages" : "facing-dark"),
  );
  $(".cover").replaceChildren(picture(cover));
  $(".cover").onclick = () => show(shots.indexOf(cover));
  $("#coverTitle").textContent = cover.title + "　/　实机截图";
}
$("#theme").onclick = () => {
  root.dataset.theme = root.dataset.theme === "light" ? "dark" : "light";
  paint();
};
$("#accent").onchange = $("#size").onchange = paint;

const reduced = matchMedia("(prefers-reduced-motion: reduce)");
for (const key of list("time-")) {
  const el = add($("#timings"), "button");
  const id = key.slice(7);
  add(el, "span", motionLabels[id]);
  add(el, "code", key);
  const track = add(el, "i");
  add(track, "b");
  add(el, "code", base[key]);
  add(el, "span", "播放 ↗");
  el.onclick = () => {
    track.getAnimations().forEach((a) => a.cancel());
    if (!reduced.matches)
      track.animate(
        [{ transform: "translateX(0)" }, { transform: "translateX(100%)" }],
        {
          duration: parseFloat(base[key]),
          easing:
            base[
              id === "press"
                ? "--ease-exit"
                : id === "hover"
                  ? "--ease-standard"
                  : "--ease-enter"
            ],
          fill: "forwards",
        },
      );
  };
}
function respectMotion() {
  $("#motionHint").textContent = reduced.matches
    ? "系统已启用减少动态效果，保留静态参数。"
    : "点击任意一行演示时长与缓动曲线。";
  for (const button of $("#timings").children) {
    button.disabled = reduced.matches;
    if (button.disabled)
      button
        .querySelector("i")
        .getAnimations()
        .forEach((a) => a.cancel());
  }
}
reduced.addEventListener("change", respectMotion);
respectMotion();
for (const key of list("ease-")) {
  const row = add($("#curves"), "div");
  add(row, "strong", key);
  add(row, "code", base[key]);
}

let current = 0;
const viewer = $("#viewer");
function show(index) {
  current = (index + shots.length) % shots.length;
  const shot = shots[current];
  $("#shotName").textContent = shot.title;
  $("#counter").textContent = current + 1 + " / " + shots.length;
  $("#caption").textContent = shot.caption;
  $(".full").classList.remove("original");
  $(".full").replaceChildren(picture(shot));
  $(".full").scrollTo(0, 0);
  if (!viewer.open) viewer.showModal();
}
$("#shotHint").textContent =
  shots.length + " 张原始截图，点击放大。用 ← → 翻页，Esc 退出。";
for (const [i, shot] of shots.entries()) {
  const btn = add($("#gallery"), "button");
  const img = picture(shot);
  img.loading = "lazy";
  img.alt = "";
  add(btn, "div").append(img);
  add(btn, "code", String(i + 1).padStart(2, "0"));
  add(btn, "span", shot.title);
  btn.onclick = () => show(i);
}
$(".full").onclick = () => $(".full").classList.toggle("original");
$("#previous").onclick = () => show(current - 1);
$("#next").onclick = () => show(current + 1);
$("#close").onclick = () => viewer.close();
viewer.onkeydown = (e) => {
  if (["ArrowLeft", "ArrowRight"].includes(e.key)) {
    e.preventDefault();
    show(current + (e.key === "ArrowLeft" ? -1 : 1));
  }
};
paint();
