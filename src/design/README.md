# 拾签 · 桌面设计目录

**当代设计档案馆，v0.6.13 Archive，2026-12-13 本次定稿。** 这份目录对应用户指定的 Windows x64 程序，适用于主窗口和独立标签浮窗。公开发布状态与版本号维持原状。后续概念图中的顶部导航、悬浮 Dock、资料日历和额外的 Motion 转场不在本次定稿范围内。

[打开离线设计目录](../../releases/v0.6.13-archive-20261213-design/index.html) · [导出的视觉变量](../../releases/v0.6.13-archive-20261213-design/tokens.json) · [原版验收说明](../../releases/v0.6.13-archive-20261213/验收说明.md)

以上相对链接指向本地交付物。仓库忽略 `releases/`，设计源文件和定稿标识保存在本目录中。

## 工具栏稳定锚点 · 本次验收

基于 4684e60。第一行左侧标题、资料数量、搜索，右侧加入文件。筛选位于第二行左侧，排序、视图和对页仍位于右侧。统一所有宽度的工具栏边距、间距与按钮尺寸，移除 900 px 阈值造成的额外横向跳动。右侧按钮仍跟随工作区右边界。

运行 `node src/design/catalog/build.mjs --stable-toolbar --check` 校验[本次标识](stable-toolbar.json)。

## 固定两行工具栏 · 历史验收

基于 471a939。[workspace-toolbar.css](../workspace-toolbar.css)统一维护两行布局。第一行为标题、搜索、筛选与加入文件，第二行为数量与排序、视图、对页。均 nowrap、justify-between。移除原来把搜索移到计数行、将工具区拆行的规则。窄栏通过边距与间距调整保持单行。

默认工作区最小 400 px，随用户字号放大。画面查找实验和列数控件启用时额外预留宽度。[InspectorPane](../InspectorPane.tsx)限制详情栏最大宽度，空间很紧时允许实际详情宽度小于通常的 300 px 下限。搜索输入展开为浮层，标题与两行按钮位置保留。

运行 `node src/design/catalog/build.mjs --fixed-toolbar --check` 校验[本次标识](fixed-toolbar.json)。

## 极窄标题栏 · 历史验收

基于 feba15c。禁止旧样式使标题组换行。工作栏不超过 420 px 时，收起态搜索与筛选移至资料数量右侧。统一 20 px 水平内边距，标题与计数保持原字号与纵向位置。工具区仍可按剩余宽度换行。

运行 `node src/design/catalog/build.mjs --narrow-header --check` 校验[本次标识](narrow-header.json)。

## 对页连续阅读 · 历史验收

基于 8972093。移除底部状态栏，标题与计数保留字号和上下间距。对页按文件 ID 保存本次浏览中访问过的阅读器节点，左右页切换复用实例。退出后释放阅读器和固定状态。阅读器的阅读位置继续遵循已有偏好。

图片和 PDF 改用已有连续阅读器，Ctrl＋滚轮缩放、普通滚轮滚动。对页内部隐藏 Markdown、HTML、图片和 PDF 的顶部工具栏，网页隐藏在线/副本模式切换。正常详情阅读器沿用原样。

运行 `node src/design/catalog/build.mjs --facing-reading --check` 校验[本次构建](facing-reading.json)。

## 对页预览 · 历史验收

基于 cec6fa9。对页两侧图片和 PDF 使用按需预览，其余类型使用已有只读阅读器。方向键在对页打开期间监听，跳过弹窗、输入框和展开的下拉菜单。标签选择复用 GlideSelect。阅读器可能按已有行为保存阅读位置和查看经历。

运行 `node src/design/catalog/build.mjs --facing-preview --check` 校验[本次构建](facing-preview.json)。

## 标题与分段切换 · 历史验收

基于工作区版 0226b74。标题保持 26 px 对应的字号变量，资料计数保留原字号，详情栏缩放不再改变标题区上下留白。极窄窗口允许工具行换行。

详情和日历日期依据共用 [RubberSegment](../ReaderControls.tsx)，由单个 Motion 滑块绘制背景。连续点击中断旧动效，从当前位置接续拉伸和回弹，时长 280 ms。按钮只显示文字状态，系统减少动态效果设置生效。按附件示例采用点击弹性形变，未启用拖拽切换。

运行 `node src/design/catalog/build.mjs --header-segments --check` 校验本次[构建标识](header-segments.json)。

## 工作区与新建项目 · 历史验收

基于日历版 `3eebba7`。见[本次标识](workspace.json)、[离线图册](../../releases/v0.6.13-workspace-20261213-design/index.html)与[验收说明](../../releases/v0.6.13-workspace-20261213/验收说明.md)。历史版本的复核命令需要使用相应提交的设计源码和构建产物。

- [图谱](../ProjectGraph.tsx)仅在进入视图时接收详情文件。多标签资料优先展开第一个所属分组，文件只显示一次，用户随后可以自由收起。暂无可用分组的当前文件显示在临时“待整理”节点中。不会向文件写入标签。
- [图谱快捷操作](../project-graph.css)固定在左下角。工作栏不超过 610 px 时，批量操作栏单独上移一行避让。列表沿用通用底部操作，选中状态只强调行。
- [日历](../calendar/calendar.css)的当日标题采用界面字体、齐线等宽数字和较小的中文单位。资料数量右对齐。月份标题沿用原衬线字体。
- [新建项目](../ProjectComposer.tsx)集中填写名称和选填目标。右侧是示意图，随名称变化，不创建任何成员。[项目区域](../project-composer.css)不超过 780 px 时优先显示表单。目标可在已有项目中查看与编辑。

```powershell
npm run build
node src/design/catalog/build.mjs --workspace --check
node scripts/check-workspace-native.cjs releases/v0.6.13-workspace-20261213/Shiqian-v0.6.13-Workspace-Windows-x64.exe
```

## 资料日历 · 新视图验收

基于已验收的浮窗修复版 `7f9ed00`，日历作为第五个工作区视图接入，入口位于看板右侧。见[本次构建标识](calendar.json)、[19 个画面的离线图册](../../releases/v0.6.13-calendar-20261213-design/index.html)及[验收说明](../../releases/v0.6.13-calendar-20261213/验收说明.md)。

- [日期计算](../calendar/dates.ts)按系统本地日期分组，周一为首列。默认按加入时间，筛选依据为修改时间时跟随筛选。缺少日期的资料可从“日期未知”查看。当前加载范围和全量计数同时显示。
- [日历视图](../calendar/MaterialCalendar.tsx)保留原结果顺序，复用缩略图、选择与打开行为。月份标题可跳转到已有资料的月份，方向键逐日或逐周切换。切换日期依据时定位到该依据下最近有资料的一天。
- [局部样式](../calendar/calendar.css)引用既有主题与设计变量。宽栏按约 61∶39 分配月历和当日资料，窄栏改为上下排列。屏幕较矮或列宽受限时改用日期标记。保留底部批量操作空间。
- [日期测试](../../scripts/check-calendar-dates.mjs)覆盖跨年、闰月、时区和大数据量。[桌面回归](../../scripts/check-calendar-native.cjs)使用隔离库和 Playwright，可另传测试图片目录。原版和浮窗版的离线图册保留各自交付时的版本信息。

```powershell
npm run build
node scripts/check-calendar-dates.mjs
node src/design/catalog/build.mjs --calendar --check
node scripts/check-calendar-native.cjs releases/v0.6.13-calendar-20261213/Shiqian-v0.6.13-Calendar-Windows-x64.exe
```

## 浮窗修复版 · 已验收

原定稿源码保存在本地分支 `codex/archive-baseline-20261213` 的提交 `d5f3947`。修复分支 `codex/archive-palette-fix-20261213` 沿用原设计变量与版本号，另存[修复版标识](palette-fix.json)和[修复版图册](../../releases/v0.6.13-archive-palette-fix-20261213-design/index.html)。按 EXE 校验值区分两个构建。

- [浮窗](../Floating.tsx)的标签列表单独滚动。选择文件标注、添加标签并排保留在底部操作栏，禁止覆盖标签命中区。布局见 [floating.css](../floating.css)，紧凑高度适配见 [apple-style.css](../apple-style.css)。
- 使用 [check-floating-actions.cjs](../../scripts/check-floating-actions.cjs) 在独立测试库中检查标签选择、新增、滚动到底和窗口缩放。脚本使用 Playwright，可通过环境变量 `PLAYWRIGHT_MODULE` 指向本地已有模块。
- 在修复分支运行下列命令。文末原版复核命令适用于原定稿前端产物。两份图册分别读取对应验收目录。

```powershell
npm run build
node src/design/catalog/build.mjs --palette-fix --check
node scripts/check-floating-actions.cjs releases/v0.6.13-archive-palette-fix-20261213/Shiqian-v0.6.13-Archive-PaletteFix-Windows-x64.exe
```

## 定稿依据

| 项目 | 值 |
| --- | --- |
| 定稿程序 | [Shiqian-v0.6.13-Archive-Windows-x64.exe](../../releases/v0.6.13-archive-20261213/Shiqian-v0.6.13-Archive-Windows-x64.exe) |
| 程序 SHA256 | `99bef2df4fc019fd47b6f2a70e5aac2ee9a835cab48f2e382b1d26c9ac772785` |
| 版本识别 | [archive.json](archive.json) 中的相对路径、程序与清单校验值、前端资源指纹、截图索引 |
| 视觉参照 | [原版的 14 张实机截图](../../releases/v0.6.13-archive-20261213/screenshots)，覆盖中英文、深浅主题、主窗口和标签浮窗 |

同版本号可以存在不同构建。判断本次定稿时按程序的 SHA256 识别。原版验收目录保持原样；设计目录单独导出。图册展示隔离测试库的原始画面，切换强调色和字号只改变规范示例。

## 从哪里改

| 维护位置 | 职责 |
| --- | --- |
| [tokens.css](tokens.css) | 字体、字号、字重、间距、圆角、交互尺寸、焦点环、时长与缓动 |
| [themes.css](themes.css) | 明暗表面层级、语义色、描边、阴影、玻璃与图谱颜色，以及现有短变量别名 |
| [accents.ts](accents.ts) | 12 套强调色的 ID、名称、深浅色值和默认选项。偏好设置与主窗口、浮窗共同使用 |
| [tag-colors.css](tag-colors.css) | 6 套标签底色与文字色、用户自定义颜色在深浅主题下的混色规则 |
| [controls.css](controls.css) | 按钮、焦点、菜单、对话框、状态栏、批量操作及空状态 |
| [workspace.css](workspace.css) | 导航、工具区、资料视图、文字封面、列表动作位置与窄容器规则 |
| [surfaces.css](surfaces.css) | 阅读器、筛选、设置、审核、标签管理、图谱与独立浮窗 |
| [motion.css](motion.css) | 共享的悬停、按压、进场和减少动态效果规则 |
| [catalog/](catalog/) | 离线参考页的模板、脚本、样式和生成工具。桌面程序不导入此目录 |

**加载顺序有视觉意义。** [style.css](../style.css) 先加载基础变量和主题。[main.tsx](../main.tsx) 按原顺序加载各组件样式，再加载共享控件、工作区、表面与动效。[appearance.ts](../appearance.ts) 保留原导出，在运行时把用户偏好映射到根元素的强调色变量和字号比例。[原标签样式入口](../tag-colors.css) 加载标签色并保留颜色编辑器的布局。

## 使用规范

### 色彩和层级

- 大面积内容使用 `--bg`，侧栏用 `--sidebar`，阅读、设置和菜单用 `--panel`，图片衬底用 `--thumb`。深色主题切换界面表面，保持资料本身的色彩。
- 文字分为 `--ink` 和 `--muted`。主操作使用 `--accent` 与 `--on-accent` 配对，轻选中态使用 `--accent-soft`，边缘使用 `--accent-edge`。群青为默认强调色。
- 看板由 `--detail-warm`、`--success`、`--danger` 配合列名区分待整理、已整理和需要关注。危险操作保留文字和原确认步骤。
- [tagColors.ts](../tagColors.ts) 按标签 ID 分配颜色。保留 `tone-*` 顺序、标签 ID 与用户自定义色优先级，避免重命名、排序和跨窗口显示时换色。
- 普通控件、悬浮操作、菜单弹窗分别使用 `--control-shadow`、`--shadow-lift`、`--shadow`。平面区域优先用 1 px 分隔线。

### 字体与尺寸

- `--font-ui` 用于导航、按钮、文字说明，`--font-editorial` 用于文字封面与对页标题，`--font-code` 用于页码、日期、技术信息。界面数字使用等宽数字特性。
- 根字号默认 13 px，用户可选 12–16 px。七级字号由 `--type-caption` 到 `--type-display`，默认约为 12、13、14、16、20、26、32 px。各级随根字号缩放。
- 间距取自 `--space-*`。标签、控件、预览、弹出层的圆角分别为 5、8、11、15 px。通用命中尺寸参考 `--tap`，图标本身可以更小。键盘焦点用 `--focus-ring`。
- [主窗口](../../src-tauri/tauri.conf.json) 默认 1360 × 870，最小 960 × 640。[侧栏](../SidebarResizeHandle.tsx) 默认 216 px，可拖至 180–360 px，收起为 68 px。[详情](../InspectorPane.tsx) 默认 420 px，受 300–900 px 和剩余内容宽度共同约束。

### 组件与行为

| 场景 | 需要保持的状态与边界 |
| --- | --- |
| 主工作区 | 左侧导航和标签索引、页标题与搜索、紧邻视图切换的对页入口、底部任务状态。默认布局不引入新导航层 |
| 瀑布流与列表 | 瀑布流选中图片使用强调色轮廓。列表选中时强调整行，添加标签常驻右下，批量操作居中，文件滚动区在操作栏上方结束 |
| 资料宽度响应 | [资料列](../WorkspaceFileColumn.tsx) 在 360、660 px 分档，宽档左右页边距 20 px，其余 12 px。工具区另有 760、560、420、350 px 容器规则 |
| 阅读与筛选 | 复用右侧面板。保留详情宽度、内容／标注／信息分组、筛选条件、焦点和草稿生命周期 |
| 对页 | [独立样式](../facing-pages/facing-pages.css) 消费共享变量。容器 730 px 及以下单列，500 px 及以下简化说明。返回后保持选择和滚动位置 |
| 图谱与浮窗 | 图谱几何和相机由原交互组件负责。浮窗与主窗口共享语义色、标签色及焦点反馈 |

### 动效

共享时长按压 80 ms、悬停 120 ms、进场 200 ms、面板 240 ms、翻页 280 ms。缓动分别见 `--ease-standard`、`--ease-enter` 和 `--ease-exit`。目录中的播放按钮演示这些参数，实机图册保留静态画面。

局部实现保留独立控制权。[瀑布流重排](../MasonryGallery.tsx) 使用 260 ms FLIP，[视图切换](../components.tsx) 使用 240 ms Web Animations，[弹性开关](../SquishSwitch.tsx) 使用 Motion，[图谱相机](../GraphCamera.tsx) 使用自定义弹簧。调整时检查连续输入、动态缩放和系统减少动态效果设置。

## 复核与维护

在项目根目录运行。需要已安装的项目依赖、支持直接运行 TypeScript 的 Node.js（本机 25.8.1），以及原验收目录和相应前端产物。导出工具只读原版文件，不调用应用 API，不访问资料库。

```powershell
# 用独立目录构建前端，并与定稿资源比对
node_modules/.bin/vite.cmd build --outDir qa/design-archive-verify
node src/design/catalog/build.mjs --dist qa/design-archive-verify

# 仅读取并重新计算，检查已导出的页面、变量和校验文件
node src/design/catalog/build.mjs --check --dist qa/design-archive-verify
```

省略 `--dist` 时会核对项目现有的 `dist/`。生成器先核实原始校验清单与每个文件，再按相对路径排序，对各文件的路径、空字节、SHA256 和换行拼接后计算前端整体指纹。校验失败会终止导出。输出位于与原目录并列的 `releases/v0.6.13-archive-20261213-design/`。

生成器还会校验 7 份样式源文件和强调色数据的组合指纹，避免用旧的构建产物为变更后的颜色或样式背书。维护时只编辑对应源文件，导出的 `index.html` 和 `tokens.json` 由生成器重建。将来调整视觉后，保留本次定稿的指纹和截图，待新版本确认后再单独建立新基准。
