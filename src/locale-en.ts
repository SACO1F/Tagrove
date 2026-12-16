export const english: Record<string, string> = Object.fromEntries(
  `
点击展开，拖动移动节点=Click to expand, drag to move the node
点击收起，拖动移动节点=Click to collapse, drag to move the node
沿用当前文件类型、目录和日期筛选；范围变化后请重新查询。=Uses the current file type, directory and date filters. Search again after changing the scope.
向量服务位置=Embedding service location
本机模型服务=Local model service
远程／云端服务=Remote / cloud service
请求发往本机回环地址；请先启动本地向量服务并安装模型。=Requests go to a loopback address on this computer. Start your local embedding service and install a model first.
正文片段和查询将发送到所填远程服务；请使用 HTTPS，并核对服务费用与数据范围。=Text chunks and queries go to the configured remote service. Use HTTPS and check costs and the data scope.
服务地址与所选位置不一致，请修改地址或切换服务位置。=The service address does not match the selected location. Change the address or location.
服务或模型改变后，旧向量不会混入新模型结果。原件与正文索引保留，请保存后重新预览发送范围并补建索引。更换地址会清除旧服务密钥。=After changing the service or model, old vectors are excluded from new-model results. Originals and content indexes remain. Save, preview the sending scope again, and build the missing index. Changing the address clears the previous service key.
我已了解新模型需要重新检查索引覆盖=I understand that index coverage must be checked for the new model
填写远程服务密钥=Enter the remote service key
高级预算与模型版本=Advanced budgets and model version
模型版本标识=Model version identifier
恢复已保存配置=Restore saved configuration
语义搜索=Semantic search
语义搜索描述=Semantic search description
用一句话设置条件=Set filters in a sentence
本机解析，预览后应用，无需模型=Parsed locally. Preview before applying. No model needed.
已含语义搜索结果=Semantic results included
范围：{0}；包含标签 {1} 个，排除标签 {2} 个。=Scope: {0}; {1} included tags and {2} excluded tags.
当前范围=Current scope
当前模型：{0}；正文可用 {1} 个，当前模型语义可用 {2} 个。=Current model: {0}; {1} files with content and {2} files available for this semantic model.
尚未配置=Not configured
尚无当前模型的可用向量，请先建立索引；这不代表资料中没有答案。=No vectors are available for the current model. Build the index first; this does not mean your files contain no answer.
语义检索尚未启用。请到搜索与索引配置向量服务，预览范围并手动建立索引。=Semantic retrieval is off. Configure an embedding service in Search & indexing, preview the scope, and build the index manually.
发送语义查询=Send semantic query
取消语义查询=Cancel semantic query
返回索引任务=Return to indexing task
通用与外观=General & appearance
资料与阅读=Files & reading
搜索与索引=Search & indexing
AI 与识别=AI & recognition
数据与隐私=Data & privacy
诊断与高级=Diagnostics & advanced
语言、主题与日常操作=Language, theme and everyday controls
导入、文件位置与预览缓存=Import, file locations and preview cache
正文索引与语义检索服务=Content indexing and semantic search services
标签建议与离线 OCR=Tag suggestions and offline OCR
Chrome 与 Edge 的本机连接=Local connections for Chrome and Edge
查看记录、备份恢复与资料交接=Viewing history, backup, recovery and transfer
本地数据目录、诊断与版本信息=Local storage, diagnostics and version information
按用途管理应用与资料库设置=Manage app and library settings by purpose
设置分组=Settings categories
第 {0} 页=Page {0}
允许离线 OCR=Allow offline OCR
关闭后暂停识别并禁止新任务，保留已有结果；重新开启后请手动重试。=Turning this off pauses recognition and blocks new tasks. Existing results remain. Retry manually after turning it on.
已开启=On
已关闭=Off
识别任务历史=Recognition task history
本机保留最近 1000 条记录，显示最近 100 条；清理结果缓存不删除历史，不随资料包交接。=Keeps the latest 1,000 records locally and shows 100. Clearing result caches preserves history. History is not included in transfer packages.
暂无识别历史=No recognition history yet
索引运行时自动检查文件修改并更新正文；暂停后停止更新，不会自动发送向量请求。=While indexing is active, changed files are checked and reindexed automatically. Pausing stops updates. No vector requests are sent automatically.
OCR 自检范围与文件明细=OCR self-test scope and file details
自检不扫描资料库中的图片或 PDF。它核对能力包文件，加载检测、方向和识别三个模型，并运行内置 64 × 64 空白图；不代表真实资料识别质量已通过。=The self-test does not scan your images or PDFs. It verifies capability files, loads the detection, orientation and recognition models, and runs a built-in 64 × 64 blank image. It does not assess recognition quality on your documents.
正在读取自检记录…=Loading self-test records…
最近一次自检=Latest self-test
尚无自检记录，请安装能力包后运行离线自检。=No self-test recorded. Install the capability pack and run the offline self-test.
该次自检已通过：清单与全部文件校验、三个模型加载、空白图运行。当前批准清单包含 {0} 个文件。=That self-test passed manifest and file verification, three-model loading and the blank-image run. The current approved manifest contains {0} files.
未完成或失败的自检不代表所有检查项通过。下方仅为当前批准清单，不是逐项通过记录。=An incomplete or failed self-test does not mean every check passed. The list below is the current approved inventory, not a per-file pass record.
引擎 {0} · 运行时 {1}=Engine {0} · Runtime {1}
以下清单列出运行时、模型和脚本；历史成功不保证安装文件此刻仍完整，每次运行前会重新校验。=The inventory lists runtime files, models and scripts. A past success does not guarantee current integrity; files are verified again before each run.
筛选能力包文件=Filter capability files
匹配 {0} 个文件，当前显示 {1} 个。={0} matching files; showing {1}.
{0} 字节={0} bytes
上一页文件=Previous files
下一页文件=Next files
偏好排序 · 实验=Preference ranking · Experimental
正在查看已保存区域，图中边框和下方坐标为保存时的记录。=Viewing the saved region. The frame and coordinates show the recorded selection.
可将比较重点缩小到原文明确说明的一个维度，再预览证据并确认发送。=Try focusing on one dimension explicitly covered by the source, then preview the evidence and confirm sending.
延续我的显式偏好=Follow my explicit preferences
默认关闭。开启后按相关度排序，仅参考所选用途下明确记录的判断。=Off by default. When enabled, sort by relevance using explicit feedback for the selected context.
所选项目已不可用，请重新选择=The selected project is unavailable. Choose another.
与已记录偏好保持相同场景=Use the same context as your recorded feedback
请填写场景并选择有效的反馈范围。=Enter a context and choose a valid feedback scope.
本次偏好排序=Preference ranking for this search
已按所选显式偏好重排=Ranked using the selected explicit preferences
本次保留普通顺序=Ordinary order retained
候选正来源最多 {0} 个 · 窗口外遗漏 {1} 条=At most {0} positive sources · {1} feedback items outside the window
核验正来源 {0} 个 · 负来源 {1} 个 · 不可用 {2} 条 · 窗口外遗漏 {3} 条=Verified positive sources {0} · Negative sources {1} · Unavailable {2} · Outside the window {3}
偏好计算用时已达上限，已恢复普通顺序。=The preference time budget was reached. Ordinary order restored.
至少需要三个不同原件的有效正反馈。=Valid positive feedback from at least three different originals is required.
本次没有可参与偏好排序的画面结果。=This search has no visual results eligible for preference ranking.
当前候选超过偏好排序上限，已保留普通顺序。=The candidate limit for preference ranking was exceeded. Ordinary order retained.
所选反馈范围已不可用，已保留普通顺序。=The selected feedback scope is unavailable. Ordinary order retained.
偏好核验已完成，结果顺序保持一致。=Preference verification completed. The order is unchanged.
当前有效向量无法应用偏好排序，已保留普通顺序。=The available vectors cannot support preference ranking. Ordinary order retained.
候选范围与固定命中保持原有约束。=Candidate scope and pinned matches follow the existing constraints.
本次偏好排序未改变结果。=Preference ranking did not change the results.
查看本次解析的反馈来源=View feedback sources resolved for this search
来源暂不可用=Source currently unavailable
场景=Context
筛选评价维度=Filter evaluation dimension
筛选场景=Filter by context
全部维度=All dimensions
筛选偏好=Filter preferences
整份资料=Whole file
显式偏好=Explicit preferences
按用途记录喜欢或不适合，收藏和项目采用各自保留。=Record likes or unsuitable choices for a purpose. Favorites and project adoption stay separate.
反馈范围=Feedback scope
全库偏好=Library preferences
项目偏好：{0}=Project preferences: {0}
归档项目仅可回看偏好。=Archived project preferences are read only.
编辑偏好=Edit preference
判断=Decision
喜欢=Liked
不适合=Unsuitable
理由（可选）=Reason (optional)
理由最多 4096 字节。来源变化时请先核对，失败会保留编辑内容。=Reasons allow up to 4096 bytes. Check changed sources first. Failed saves keep your draft.
保存偏好=Save preference
偏好已保存=Preference saved
反馈场景=Feedback context
例如：展馆入口=For example: exhibition entrance
评价维度=Evaluation dimension
开始评价=Start evaluation
已记录偏好=Recorded preferences
正在加载…=Loading…
此范围尚无偏好。请从资料或图片区域入口开始评价。=No preferences in this scope yet. Start from a file or image region.
已清除=Cleared
来源缺失=Source missing
判断和理由已清除=Decision and reason cleared
返回首页=First page
重置此范围=Reset this scope
清除判断和理由，保留版本占位；其他范围、收藏和项目采用不受影响。=Clear decisions and reasons while keeping version markers. Other scopes, favorites and project adoption stay unchanged.
将清除 {0} 条有效判断。确认前取消不会修改资料。=This will clear {0} current decisions. Canceling before confirmation makes no changes.
已清除 {0} 条判断=Cleared {0} decisions
确认重置此范围=Confirm scope reset
预览重置=Preview reset
评价资料=Evaluate file
评价区域=Evaluate region
整体=Overall
图谱操作=Graph controls
图谱画布=Graph canvas
居中并适应窗口=Center and fit to view
展开或收起悬浮栏=Toggle floating panel
展开全部节点=Expand all nodes
放大画布=Zoom in canvas
缩小画布=Zoom out canvas
适应画布=Fit canvas
打开原资料=Open original file
撤回编辑=Undo edit
研究板=Research board
项目问答=Project Q&A
研究任务=Research task
比较案例=Compare cases
寻找反证=Look for counterevidence
选择 2 至 4 个案例=Select 2 to 4 cases
移除案例=Remove case
正在读取案例…=Loading cases…
要检验的判断=Judgment to test
比较重点=Focus of comparison
支持判断的证据=Supporting evidence
反对或限制判断的证据=Counterevidence or limitations
本次未找到支持证据。=This run found no supporting evidence.
本次未找到反对或限制证据。=This run found no counterevidence or limitations.
案例比较结果=Case comparison
比较维度=Dimension
空间组织=Spatial organization
遮蔽=Shelter
材料=Materials
适用条件=Applicable conditions
未提供=Not provided
正在查找证据…=Finding evidence…
正在等待模型并核对引文…=Waiting for the model and checking citations…
历史来源，显示运行时的摘录=Historical source. Showing excerpts from the original run.
暂时无法核验来源=Sources cannot be checked right now
来源核验通过=Sources verified
研究历史=Research history
正在读取研究历史…=Loading research history…
暂无已保存的研究。=No saved research yet.
正在读取研究记录…=Loading research record…
已人工确认=Confirmed by you
待人工确认=Awaiting your confirmation
研究问题=Research question
检索词（选填，用空格分隔）=Keywords (optional, separated by spaces)
留空时用问题查找摘录。完整问句可能无法匹配，可填写原文中的短词，例如“荷载”或“屋顶”，多个词用空格分隔。=Leave blank to search with the question. Full sentences may not match. Try short words from the source, such as “load” or “roof”, separated by spaces.
本次未找到可发送的摘录，尚未调用模型。这不表示资料中没有答案。=No excerpts are available to send for this search. The model has not been called. This does not mean the sources contain no answer.
本次检索内容：{0}=Search text used: {0}
请用原文中的短词重新检索；也可检查项目是否已保存正文摘录、来源是否有效。=Try short words from the source, or check that this project has saved text excerpts with valid sources.
修改检索词=Edit keywords
证据来自本项目已保存的正文摘录。问题和检索词各最多 256 个字符。=Evidence comes from text excerpts saved in this project. The question and keywords can each have up to 256 characters.
预览证据=Preview evidence
发送预览=Review before sending
确认后将问题和以上摘录发送给下列模型服务。=Confirm to send the question and excerpts above to the model service below.
发送模型=Model
服务地址=Service address
确认发送=Confirm and send
请在偏好设置中配置模型和服务地址。=Configure a model and service address in Settings.
证据不足。请调整检索词，或先为项目保存正文摘录。=Not enough evidence. Adjust the keywords or save text excerpts to this project.
模型原答=Original model answer
证据不足，未形成结论。=There was not enough evidence for a conclusion.
核验过的引文=Verified citations
待解问题=Open questions
查看本次全部证据=View all evidence for this run
正在保存研究记录…=Saving research record…
保存研究记录=Save research record
放弃未保存的结果=Discard unsaved answer
人工确认结论=Your confirmed conclusion
请重新运行研究后再确认结论。=Run the research again before confirming a conclusion.
正在确认结论…=Confirming conclusion…
填写你认可的结论=Write the conclusion you agree with
保存人工确认=Save your conclusion
清除未保存的结论=Clear unsaved conclusion
长期问题=Saved questions
长期问题列表=Saved questions list
保存想持续研究的问题，拾签会在本机检查新增或变更的资料。=Save a question to revisit. Shiqian checks new or changed items on this device.
新建问题=New question
刷新=Refresh
正在读取长期问题…=Loading saved questions…
还没有长期问题。=No saved questions yet.
检查已启用=Checks enabled
检查已暂停=Checks paused
编辑问题=Edit question
问题内容=Question
问题内容最多 256 个字符。=A question can have up to 256 characters.
检查范围=Check scope
全库=Entire library
项目 · {0}=Project · {0}
其他项目=Other project
检查间隔（分钟）=Check interval (minutes)
改写问题或更换范围后，将重新积累线索。=Changing the question or its scope starts a fresh findings history.
新问题默认暂停，保存后可启用检查。=New questions start paused. Enable checks after saving.
保存问题=Save question
每 {0} 分钟检查=Check every {0} minutes
暂停检查=Pause checks
启用检查=Enable checks
变化摘要=Change summaries
还没有线索变化。=No changes to report yet.
新增 {0} 条，失效 {1} 条={0} new, {1} invalidated
最新摘要=Latest summaries
更早摘要=Older summaries
线索=Findings
还没有匹配到线索。=No findings yet.
历史来源=Historical source
{0} 个当前来源={0} current source(s)
旧线索已失效=Finding invalidated
已认可=Accepted
已拒绝=Rejected
未判断=Not reviewed
判断线索：{0}=Review finding: {0}
认可线索=Accept finding
拒绝线索=Reject finding
清除判断=Clear decision
问题已变化，请刷新。=The question changed. Refresh to continue.
研究板 · 实验=Research board · Experimental
并置文字与保存引用，整理它们之间的关系。拖动结束和文字停顿后自动保存。=Arrange notes and saved references, then connect their relationships. Changes save after dragging and when typing pauses.
选择研究板=Select a board
新研究板名称=New board name
创建研究板=Create board
正在读取研究板…=Loading board…
草稿已保留。可重试保存；若其他窗口已更新，请先保留草稿文字，再重新读取。=Your draft is preserved. Retry saving, or copy your draft text and reload if another window has updated the board.
研究板名称=Board name
保存已暂停=Saving paused
有未保存修改=Unsaved changes
已保存到本机=Saved locally
保存草稿=Save draft
重新读取研究板=Reload board
导出研究板=Export research board
保存研究板导出包=Save research board export
ZIP 压缩包=ZIP archive
已保存 ZIP，包含 {0} 张原图。=ZIP saved with {0} original image(s).
{0} 张原图因来源不可用而省略。={0} original image(s) omitted because their sources were unavailable.
解压后打开 index.html，即可离线阅读。=Extract the ZIP and open index.html to read it offline.
ZIP 包含离线阅读页、Markdown 和来源清单。=The ZIP includes an offline reading page, Markdown, and a source list.
导出范围=Export scope
整张研究板=Entire research board
自选卡片=Choose cards
交接为资料包…=Hand off as package…
交接选定卡片与引用。可选择随包附带的原件。=Hand off the selected cards and references. Choose which originals to include.
研究板「{0}」· {1} 张卡片=Research board “{0}” · {1} card(s)
{0} 条引用已缺失或移除，交接时保留占位。={0} missing or removed reference(s) will be included as placeholders.
研究板资料包已导出=Research board package exported
研究板已导入=Research board imported
已选 {0} / {1} 张卡片={0} of {1} cards selected
全选=Select all
清空选择=Clear selection
要导出的卡片=Cards to export
卡片 {0} · {1}=Card {0} · {1}
重试预览=Retry preview
阅读页信息（可选）=Reading page details (optional)
署名=Byline
许可说明=License notes
署名最多 120 字符，许可说明最多 2,000 字符。=Use up to 120 characters for the byline and 2,000 for the license notes.
正在核对导出来源…=Checking export sources…
{0} 条引用的来源缺失或需要核对，导出中会标明状态。={0} reference(s) need review or have missing sources. Their status is included in the export.
随包附带的原图=Original images to include
未找到原件=Original file not found
原件缺失=Original missing
来源待核对=Source needs review
暂时无法验证=Unable to verify
当前范围没有图像引用。=There are no image references in this scope.
正在导出…=Exporting…
保存 ZIP…=Save ZIP…
资料库有更新，重新读取可查看最新研究板。=The library changed. Reload to see the latest board.
添加文字卡片=Add note card
已有引用=Saved references
选择保存引用=Select a saved reference
添加引用卡片=Add reference card
加载更多引用=Load more references
研究板画布=Board canvas
从一张卡片开始=Start with a card
添加文字卡片，或把项目中已保存的引用放到这里。=Add a note card or bring in a saved reference from this project.
研究板编辑=Board editor
卡片文字=Card text
分组名称=Group name
此卡片保留保存引用的身份，原件变化时需要重新核对。=This card keeps the saved reference identity. Check it again if the original changes.
横坐标=Horizontal position
纵坐标=Vertical position
编辑连线=Edit connection
关系类型=Relationship
连线说明=Connection note
选择卡片或连线=Select a card or connection
拖动卡片排列，拖动两侧连接点建立关系；也可以用下方列表连接。=Drag cards to arrange them. Join the side handles or use the lists below to connect cards.
移除选中内容=Remove selected content
连接两张卡片=Connect two cards
起点卡片=Source card
终点卡片=Target card
选择卡片=Select a card
卡片 {0}=Card {0}
建立连线=Create connection
研究板操作记录=Board history
仅当前版本的最新编辑可撤回；创建与补偿记录不可撤回。=Only the latest edit at the current version can be undone. Creation and compensation records cannot be undone.
编辑研究板=Edit board
撤回这次编辑=Undo this edit
为这个项目创建一个研究板，再添加卡片。=Create a board for this project, then add cards.
重新读取研究板会替换当前草稿，请先保留需要的文字。=Reloading replaces the current draft. Copy any text you want to keep first.
移除研究板内容？=Remove board content?
只移除板上的卡片或连线，不删除原资料和保存引用。=This removes cards or connections from the board. Original files and saved references are kept.
撤回这次研究板编辑？=Undo this board edit?
将恢复编辑前的内容，后续修改或版本变化时会拒绝撤回。=Restore the content before this edit. Undo is rejected if later edits or version changes exist.
文字卡片=Note card
引用卡片=Reference card
分组=Group
相关=Related
支持=Supports
对照=Contrasts
引用 {0}=Reference {0}
查找已保存的图片区域 · 实验=Search saved image regions · Experimental
选择本页已保存的区域，再描述要找的画面。最多显示前5个相似候选，不代表全部符合描述。=Select saved regions on this page and describe the scene. Up to five similar candidates are shown; they may not satisfy every condition.
本页没有可查询的图片区域，请先保存图片区域引用。=No searchable image regions on this page. Save an image region reference first.
查询区域=Regions to search
区域 {0}=Region {0}
区域画面描述=Describe the region
查找所选区域=Search selected regions
正在本机查询区域，首次编码需要等待…=Searching regions locally. Initial encoding may take a while…
已查询 {0} 个区域 · 显示前 {1} 个候选=Searched {0} regions · Showing the first {1} candidates
来源暂不可用=Source temporarily unavailable
文字查询加速包=Text query acceleration pack
连续文字查询加速 · 试验=Continuous text query acceleration · Experimental
已启用，本次运行可复用文字模型=Enabled: text model reuse is available for this run
加速包已安装，尚未启用=Acceleration pack installed; not enabled
尚未安装文字查询加速包=Text query acceleration pack is not installed
安装后不会自动启用；重启后需重新启用。首次启用和首次查询需要完整校验。=Installation does not enable acceleration. Enable it again after restarting. Initial enablement and the first query require full verification.
查询已暂停，请重试启用或关闭加速以恢复。=Queries are paused. Retry enabling or turn off acceleration to resume.
文字查询加速包路径=Text query acceleration pack path
选择加速包=Choose acceleration pack
安装加速包=Install acceleration pack
正在校验并启用…=Verifying and enabling…
启用加速=Enable acceleration
关闭加速并恢复普通查询=Turn off acceleration and resume regular queries
当前平台暂不支持文字查询加速。=Text query acceleration is unavailable on this platform.
视觉缓存损坏后已重建，损坏目录已保留。请核验当前范围覆盖，并为待索引图片重新建立索引。=The damaged visual cache was rebuilt and its old directory preserved. Check coverage for the current scope and index pending images again.
视觉能力包路径=Visual pack path
 · 上次完整校验通过= · Last integrity check passed

视觉模型实验包=Visual model experiment pack
画面查找 · 实验=Visual search · Experimental
使用当前标签、目录和日期范围；每次最多 50 张图片。相似度不是准确率，结果仍需核验。=Uses the current tag, folder and date range; up to 50 images. Similarity is not accuracy. Verify the results.
视觉能力与索引=Visual capability and index
视觉能力已安装=Visual capability installed
尚未安装视觉能力，查询将保留本地结果=Visual capability is not installed. Queries keep local results.
 · 完整校验通过= · Integrity verified
选择视觉能力包=Choose visual pack
安装视觉能力=Install visual capability
校验视觉能力=Verify visual capability
独立模型约 703 MiB，展开约 834 MiB；任务和会话不跨重启恢复。=Model pack: about 703 MiB, 834 MiB extracted. Tasks and sessions do not survive restart.
核验当前范围覆盖=Check range coverage
索引当前图片范围=Index current image range
恢复视觉任务=Resume visual task
取消视觉任务=Cancel visual task
范围 {0} 张 · 可用 {1} · 待编码 {2}=Range: {0} images · Ready: {1} · Pending: {2}
本次完成 {0}/{1} · 新编码 {2} · 复用 {3} · 失败 {4} · 剩余 {5}=Completed {0}/{1} · Encoded {2} · Reused {3} · Failed {4} · Remaining {5}
 · 正在处理= · Processing
画面描述=Visual description
例如：白色混凝土建筑外墙=For example: a white concrete building facade
按画面查找=Search visually
取消查询=Cancel query
正在本地处理，请稍候…=Processing locally. Please wait…
共 {0} 项 · 画面候选 {1}={0} results · {1} visual candidates
 · 当前显示本地降级结果= · Showing local fallback results
画面相似度 {0}=Visual similarity {0}
本地匹配=Local match
当前范围暂无结果，可先核验索引覆盖。=No results in this range. Check index coverage first.
加载更多画面结果=Load more visual results

。Office 每文件最多提取 2 MiB 正文、20,000 个位置；DOCX／XLSX 源文件上限 32 MiB，CSV／TSV 上限 8 MiB。公式只读已保存的原始结果。PDF 源文件上限 32 MiB，最多前 500 页、单页 256 KiB、正文合计 2 MiB；扫描页可在阅读器按页 OCR，加密 PDF 不索引。=. Office text: 2 MiB and 20,000 positions per file; DOCX/XLSX sources: 32 MiB; CSV/TSV: 8 MiB. Saved formula results only. PDF text: 32 MiB sources, first 500 pages, 256 KiB per page, 2 MiB total. Recognize selected scanned pages in the reader; encrypted PDFs are not indexed.

安装能力包后可识别图片与选定 PDF 页。启用正文索引后，OCR 文字参与查找；有效文字页自动跳过。=Recognize images and selected PDF pages after installing the capability pack. Enable the content index to search OCR text; valid text pages are skipped.

文字层超限，请使用原有正文索引=Text layer exceeds the limit. Use the existing text index.
此页已有有效文字层，已跳过 OCR=This page has a valid text layer. OCR was skipped.
此页已加入离线队列，可在偏好设置查看或暂停=Page added to the offline queue. View or pause it in Preferences.
正在准备选定页…=Preparing selected page…
识别第 {0} 页=Recognize page {0}
按页检查文字层 · 最多前 500 页 · 本地处理=Checks each text layer · First 500 pages · Local processing
此页未识别到文字=No text recognized on this page
第 {0} 页 OCR 文字（{1} 行）=Page {0} OCR text ({1} lines)
置信值不是准确率；请对照原页核验=Confidence is not accuracy. Check against the original page.
（低置信值）= (low confidence)
PDF OCR=PDF OCR

图片 OCR=Image OCR
识别此图片=Recognize image text
图片 OCR 文字 · {0} 行=Image OCR text · Lines: {0}
OCR 为机器识别文字，置信值不是准确率。点击文字可核对原图；开启正文索引后可搜索。=OCR text is machine recognized; confidence is not accuracy. Select a line to check the image. Enable the content index to search.
未识别到文字；可核对空白、清晰度和文字方向。=No text detected. Check for blank content, legibility, and text direction.
识别置信值 {0}=Recognition confidence {0}
 · 请核对原图= · Check the source image
此处显示前 200 行，搜索仍覆盖已索引的全部识别行。=Showing the first 200 lines; search covers all indexed lines.
尚无可用 OCR 文字，可点击识别此图片；任务进度在偏好设置的离线 OCR 中查看。=No OCR text available. Select Recognize image text; track progress in Preferences under Offline OCR.
OCR 定位：{0}=OCR location: {0}
OCR 命中区域=OCR matched region
安装能力包后可在图片阅读器中识别文字。启用正文索引后，OCR 文字参与查找；PDF 页识别将在后续阶段开放。=Install the capability pack to recognize image text in the reader. Enable the content index to search OCR text. PDF page OCR will follow in a later stage.
启用正文索引以查找 OCR 文字=Enable content index for OCR search


离线 OCR · 可选=Offline OCR · Optional
拾签 OCR 能力包=Tagrove OCR capability pack
安装能力包并运行离线自检。普通使用无需安装 Python，图片文字检索和 PDF 页识别将在后续阶段开放。=Install a capability pack and test it offline. No Python installation is needed. Image text search and PDF page OCR will be added in later stages.
离线能力包已安装；首次使用或变更后请运行自检。=Offline capability pack installed. Run the self-test before first use or after changes.
尚未安装离线能力包，其他查找功能仍可使用。=Offline capability pack not installed. Other search features remain available.
OCR 能力包位置=OCR capability pack location
OCR 能力包路径=OCR capability pack path
选择或粘贴 .sqvisionpack 路径=Choose or paste a .sqvisionpack path
选择 OCR 能力包=Choose OCR capability pack
安装离线能力包=Install offline capability pack
运行离线自检=Run offline self-test
暂停离线任务=Pause offline tasks
重试未完成离线任务=Retry unfinished offline tasks
清理 OCR 任务缓存=Clear OCR task cache
关闭程序后任务不会自行恢复；重启后可手动重试。清理只删除 OCR 任务和结果缓存，保留原件与标注。=Tasks do not resume automatically after closing the app. Retry manually after restart. Clearing removes only OCR tasks and cached results; originals and annotations are kept.
离线任务：共 {0} 项，等待或运行 {1} 项；显示最近 50 项。=Offline tasks: {0} total, {1} waiting or running; showing the latest 50.
离线自检=Offline self-test
图片识别任务=Image recognition task
等待离线处理=Waiting for offline processing
离线处理中=Processing offline
已中断，等待重试=Interrupted; retry to continue
离线任务已完成=Offline task completed
离线任务失败=Offline task failed
离线任务已取消=Offline task cancelled
取消离线任务=Cancel offline task
原文件、标注和相关项目引用一起交接。=Hand off originals, annotations, and related projects and references.
包含 {0} 个项目、{1} 条成员用途和 {2} 条引用。=Includes {0} projects, {1} memberships, and {2} references.
部分交接：{0} 条成员未包含，{1} 条引用仅保留摘录或区域信息。=Partial handoff: {0} memberships omitted; {1} references retain only excerpts or region details.
当前库已有同源资料或项目；请在独立资料库接收，当前版本不自动合并。=This library already has objects from the same origin. Receive into an independent library; automatic merging is not supported.
来源修订已变化，请刷新后重新核对。=The source revision changed. Refresh and review it again.
PDF 第 {0} 页=PDF page {0}
Word 第 {0} 段或块=Word paragraph or block {0}
提取正文=Extracted text
关闭区域查看=Close region view
取消新建引用=Cancel new reference
引用与操作=References and operations
保存用户选择的原文或图像区域。原件变化后需要重新核对，旧引用不会自动改绑。=Save selected source text or image regions. Changed originals require review; saved references are never silently rebound.
新建引用=New reference
引用来源资料=Reference source
选择当前页项目成员=Select a member on this page
选择提取正文中的文字，或填写 Unicode 字符区间。跨页或跨单元格的选择会被拒绝。=Select extracted text or enter Unicode character offsets. Selections spanning pages or cells are rejected.
起始字符=Start character
结束字符=End character
在图片上拖动选择区域，或填写 0～1 的归一化坐标。=Drag on the image to select a region, or enter normalized coordinates from 0 to 1.
选择引用区域=Select reference region
区域横坐标=Region X
区域纵坐标=Region Y
区域宽度=Region width
区域高度=Region height
引用说明=Reference note
引用已保存=Reference saved
保存引用=Save reference
已保存引用=Saved references
尚无引用。请选择项目资料保存摘录或区域。=No references yet. Select a project member to save a quote or region.
引用读取失败=Could not load reference
引用尚未加载=Reference not loaded yet
引用已移除或不可用=Reference removed or unavailable
引用状态未刷新=Reference status needs refreshing
刷新引用状态=Refresh reference status
区域位置：左 {0}%，上 {1}%，宽 {2}%，高 {3}%=Region: left {0}%, top {1}%, width {2}%, height {3}%
保存区域预览=Saved region preview
正在读取区域预览=Loading region preview
预览保存区域=Preview saved region
区域预览不可用，请刷新引用状态后重试。=Region preview is unavailable. Refresh reference status and try again.
原图与保存引用区域=Original image with the saved reference region
框线标示保存区域，图片按原比例显示。=The outline marks the saved region. The image keeps its original proportions.
添加分组=Add group
新分组=New group
所属分组=Parent group
画布顶层=Canvas root
解散分组=Dissolve group
解散分组？=Dissolve this group?
保留组内卡片及其连线，只移除分组边框。=Keep the cards and their connections and remove the group frame.
坐标相对所属分组；移动分组时卡片随之移动。=Coordinates are relative to the parent group. Cards move with the group.
移除此分组会保留组内卡片及其连线。=Removing this group keeps its cards and their connections.
原文摘录=Source quote
图像区域=Image region
当前有效=Current
待核对=Needs review
暂时无法核验=Cannot verify currently
来源修订=Source revision
定位原文=Locate source text
查看保存区域=View saved region
保存说明=Save note
编辑说明=Edit note
删除引用=Delete reference
持久操作记录=Durable operation history
仅可撤回仍处于当前版本的操作；后续修改不会被覆盖。撤回创建项目会将其归档。=Only operations at the current version can be undone. Later edits are protected. Undoing project creation archives it.
保存项目成员=Save project member
修改引用=Change reference
查看操作前后=View before and after
撤回此操作=Undo this operation
刷新记录=Refresh history
确认引用操作=Confirm reference operation
确认撤回此操作？将新增补偿记录，不删除原始操作。=Undo this operation? A compensation record will be added; the original operation remains.
确认删除此引用？原文件和项目成员不受影响，可在操作记录中撤回。=Delete this reference? Original files and project members are preserved. This can be undone in operation history.
确认操作=Confirm operation
显示时区：{0}=Display timezone: {0}
查看时间=Viewed time
查看起始日期=Viewed start date
查看结束日期=Viewed end date
查看与使用记录=Viewing and usage history
默认关闭。开启后，仅记录应用内实际展示约 2 秒的内容；后台、列表缩略图和未加载的预览不计入查看。=Off by default. Records content actually shown in the foreground for about 2 seconds. Background views, thumbnails and unloaded previews do not count.
打开原件仅表示应用发起打开，不证明已阅读；加入项目和采用决定也会单独记录。=Opening an original only records the launch, not reading. Joining a project and explicit decisions are recorded separately.
记录查看与使用事件=Record viewing and usage events
记录保留范围=History retention
最近 {0} 天=Last {0} days
查看记录范围=Viewing history coverage
仅查询已记录的应用内查看；开启前、暂停期间和已清除的历史不会自动补写。=Searches recorded in-app views only. History before enabling, during pauses or after clearing is never automatically reconstructed.
当前已暂停记录，已有历史仍可查询。=Recording is paused. Existing history remains searchable.
保留最近 {0} 天，当前有 {1} 条查看记录。=Retaining the last {0} days, with {1} recorded views.
查看 {0} 段记录范围=Show {0} recording intervals
至今=Present
尚无可用记录范围。=No recording interval is available yet.
清除查看与使用记录=Clear viewing and usage history
正在加载记录设置…=Loading history settings…
清除查看与使用记录？=Clear viewing and usage history?
将删除本库全部查看与使用事件及旧记录范围。项目、用途、文件和阅读位置保留；已有备份可能仍包含历史。=Deletes this library's viewing and usage events and recording intervals. Projects, purposes, files and reading positions are preserved. Existing backups may still contain history.
确认清除记录=Confirm clearing history
项目=Projects
项目草稿尚未保存=Project draft not saved
关闭将放弃未保存的项目名称、目标或用途。请先保存，或明确放弃草稿。=Closing discards the unsaved project name, goal or purpose. Save first or explicitly discard the draft.
加入项目=Add to project
项目工作区=Project workspace
围绕目标整理资料，保留每次选择的用途。=Organize evidence around a goal and record why each item matters.
新建项目=New project
项目列表=Project list
项目筛选=Filter projects
全部项目=All projects
进行中=Active
已归档=Archived
暂无项目。新建一个项目，开始整理资料。=No projects yet. Create one to organize your evidence.
正在加载项目…=Loading projects…
更多项目=More projects
重新加载项目=Reload project
项目已创建，可从所选资料、集合或标签添加成员。=Project created. Add selected items, a collection or a tag.
项目名称=Project name
项目目标=Project goal
这个项目要解决什么问题？=What question should this project answer?
名称最多 120 字；目标和用途各最多 16 KiB。=Names allow up to 120 characters; goals and purposes allow up to 16 KiB each.
创建项目=Create project
刷新项目=Refresh project
编辑项目=Edit project
归档项目=Archive project
恢复项目=Reactivate project
资料库已更新；刷新可查看最新项目内容。=The library changed. Refresh to see the latest project details.
项目已保存=Project saved
保存项目=Save project
尚未填写目标。可编辑项目，说明这组资料的用途。=No goal yet. Edit this project to explain what these items are for.
添加项目资料=Add project items
添加资料=Add items
项目资料来源=Source of project items
预览成员=Preview members
确认后保存当次成员；集合仍保持动态。已有成员的用途和状态不会被覆盖。=Confirmation saves the current matching items. Collections stay dynamic; existing purposes and decisions are preserved.
可回到资料列表多选资料，再点击“加入项目”。=Select items in the library, then choose “Add to project”.
匹配 {0} 份，新增 {1} 份，已有 {2} 份={0} matching items, {1} new, {2} already included
已在项目中=Already included
已加入 {0} 份资料，保留 {1} 份已有成员。=Added {0} items; preserved {1} existing members.
确认加入 {0} 份资料=Confirm adding {0} items
项目成员=Project members
项目资料=Project items
用途与采用状态仅属于本项目=Purpose and decisions apply to this project only
先选入与目标有关的资料=Start with items that support your goal
从上方预览所选资料、集合或标签，再确认加入。=Preview selected items, a collection or a tag above, then confirm.
已从资料库移除=Removed from library
原件暂不可用=Original unavailable
项目用途与状态已保存=Project purpose and decision saved
在本项目中的用途=Purpose in this project
采用状态=Decision
保存用途与状态=Save purpose and decision
尚未填写用途=No purpose recorded yet
编辑用途=Edit purpose
从项目移除 {0}=Remove {0} from project
从项目移除资料？=Remove this item from the project?
仅解除本项目关系，原文件、全局备注和标签会保留。=Only this project membership is removed. The original, global note and tags are preserved.
移出项目=Remove from project
已移出项目，原资料保留。=Removed from project. The library item is preserved.
项目成员分页=Project member pages
第 {0}–{1} 份，共 {2} 份=Items {0}–{1} of {2}
让资料围绕一个目标=Give your evidence a shared goal
新建项目，选入资料，再记录为什么参考或采用它。=Create a project, select evidence and record why you reference or adopt it.
放弃未保存的修改？=Discard unsaved changes?
切换项目会放弃当前编辑框中的草稿。=Switching projects discards the current editor draft.
放弃修改=Discard changes
重新加载会用已保存内容替换当前草稿。=Reloading replaces the current draft with the saved content.
所选资料（{0}）=Selected items ({0})
集合 · {0}=Collection · {0}
标签 · {0}=Tag · {0}
参考=Reference
考虑中=Considering
已采用=Adopted
不采用=Rejected
暂缓=On hold
本轮请求上界=Request upper bound for this run: 
片段覆盖与预算=Chunk coverage and budget
本轮最多发送 {0} 段，当前投影共 {1} 段。=This run sends up to {0} chunks out of {1} projected chunks.
发送字符 / 字节=Characters / bytes to send
每批最多片段=Maximum chunks per request
已有缓存 / 新增上界=Existing cache / estimated additions
新旧共存载荷上界=Estimated payload with old and new data
Token 数未知，字符不等于 token；服务限额与费用需按所选模型核对。磁盘页和 WAL 开销另计。=Token count is unknown; characters are not tokens. Check the selected model for service limits and pricing. Database pages and WAL use additional disk space.
尚未知晓模型维度，缓存按最大维度保守估算。=Model dimensions are not known yet. Cache estimates conservatively use the maximum dimension.
本轮仅处理部分片段。已完成批次会保留，下次预览可继续。=This run covers only some chunks. Completed batches are saved; preview again to continue.
受限于：=Limited by: 
预览范围达到上限，请分批选择文件。=The preview limit was reached. Select files in smaller groups.
请求次数=Request count
发送字符=Characters to send
片段数量=Chunk count
缓存容量=Cache capacity
每段字符上限=Character limit per chunk
每轮发送字符预算=Character budget per run
每轮新片段预算=New chunk budget per run
部分完成，待续建=Partially complete; ready to continue
确认本机复用=Confirm local reuse
当前修订的片段覆盖已完成：{0} 个文件。=Chunk coverage is complete for {0} current file revisions.
本轮记录：{0} 次请求尝试，{1} 段，{2} 字符，{3} 个已保存批次。=This run: {0} request attempts, {1} chunks, {2} characters, {3} saved batches.
我确认向此服务发送预览中列出的正文片段和搜索文字；不自动发送文件名、路径或标签。服务可能收费。=I consent to sending the previewed text chunks and search text to this service. File names, paths, and tags are not sent automatically. The service may charge fees.
使用已提取正文的结构片段，向量最多 2048 维，逻辑载荷预算 32 MiB。取消后保留已完成批次，迟到结果不提交；继续处理前重新预览。已发送请求仍可能计费。关闭、重启与精确搜索不会调用服务，语义缓存不随资料包或备份迁移。=Uses structural chunks from extracted text, up to 2048 dimensions and a 32 MiB payload budget. Cancelling preserves completed batches and rejects late results. Preview again before continuing. Sent requests may still be billed. Closing, restarting, and exact searches do not call the service. Semantic caches are excluded from packages and backups.
个文件（单次最多选择 2,000 个）。图片等没有可用正文的文件会跳过；未完成正文索引的文件需等待处理。=files (up to 2,000 per selection). Files without usable text, including images, are skipped. Wait for unfinished text indexing.
导入提示消失后仍可在这里处理；重启保留记录，不自动发送请求。最多保留最近 2,000 个文件，每次选择不超过 2,000 个。=Process files here after the import prompt closes. Records survive restarts; requests are never sent automatically. Keeps the latest 2,000 files, with up to 2,000 files per selection.
取消智能补充=Cancel semantic search
已取消智能补充，保留当前本地结果；已发送请求仍可能计费。=Semantic search cancelled. Current local results are preserved; requests already sent may still be billed.
此经历或时间表达尚不能执行；看过和使用记录不能按修改时间代替。=This history or time expression is not supported yet. Viewing and usage records cannot be replaced by modification time.
日期控件按本机时区显示，编辑时重新计算该日期边界。=Date controls use the device timezone. Editing recalculates that boundary in the device timezone.
加入起始日期=Added start date
加入结束日期=Added end date
当前筛选含有本入口不支持的条件，请调整后重新预览。=The current filters contain an unsupported condition. Adjust them and preview again.
日期依据=Date basis
自动识别，未说明时按修改时间=Automatic; modification time unless specified
加入时间=Added time
应用方式=Apply mode
替换当前筛选=Replace current filters
与当前筛选取交集=Intersect with current filters
日期时区=Date timezone
合并后的筛选=Merged filters
查看合并前的条件=View previous conditions
描述与所选日期依据冲突，请明确使用修改时间或加入时间。=The description conflicts with the selected date basis. Choose modification or added time.
该日历边界在所选时区不存在或有歧义，请调整范围或时区。=This calendar boundary is missing or ambiguous in the selected timezone. Adjust the range or timezone.
文件类型没有交集，请修改描述或选择替换筛选。=The file types do not intersect. Revise the description or replace the filters.
范围无法同时满足，请修改描述或选择替换筛选。=The scopes cannot both be satisfied. Revise the description or replace the filters.
时间范围没有交集，请修改日期或选择替换筛选。=The date ranges do not intersect. Revise the dates or replace the filters.
当前入口不能同时叠加不同日期依据，请选择同一依据或替换筛选。=Different date bases cannot be combined here. Use the same basis or replace the filters.
当前任一标签与新增条件不能无损合并，请先调整标签匹配方式。=The existing tag OR group cannot be combined without changing its meaning. Adjust the match mode first.
当前筛选包含已失效标签，请刷新后重新预览。=The current filters contain a missing tag. Refresh and preview again.
当前查找内容与新内容不同，请先清空当前查找或选择替换。=The search texts differ. Clear the current search or replace the filters.
智能补充会话不能直接合并，请先退出会话或选择替换筛选。=A semantic session cannot be merged here. Exit the session or replace the filters.
请先解决以下条件=Resolve these conditions first
存在未解决条件，修改描述后才能应用。=Resolve the unsupported conditions before applying this description.
标签的或者关系尚未接入，请使用工作台的匹配方式。=Tag OR expressions are not supported here yet. Use the workspace match mode.
用于本地查找的内容：{0}=Local search text: {0}
没有剩余查找内容，仅应用已识别的筛选条件。=No remaining search text; only the recognized filters will be applied.
尚未执行：{0}。{1}=Not applied: {0}. {1}
标签不存在，请选择已有标签或修改描述。=This tag does not exist. Choose an existing tag or revise the description.
标签名称有歧义，请使用完整且唯一的名称。=This tag name is ambiguous. Use a full and unique name.
标签引号未闭合，请补全引号。=The tag quotation is not closed. Add the closing quotation mark.
同一标签不能同时包含和排除，请修改描述。=The same tag cannot be included and excluded. Revise the description.
范围条件冲突，请只保留一个范围。=The scope conditions conflict. Keep only one scope.
存在多个时间范围，请先只保留一个。=Multiple time ranges were found. Keep only one for now.
滚动时间范围只支持最近 1～3650 天。=Rolling time ranges support the last 1 to 3650 days.
日历日期需要时区解释，当前请使用最近几天的修改时间。=Calendar dates need timezone interpretation. Use a rolling range of modification days for now.
加入、查看和使用经历尚未接入此入口，不能按修改时间代替。=Added, viewed, and usage history are not supported here yet. Modification time cannot substitute for them.
此否定条件尚不能执行；标签排除请写排除「标签名」。=This negative condition is not supported yet. To exclude a tag, write 排除「tag name」.
描述尚不能执行，请修改后重新预览。=This description cannot be applied yet. Revise it and preview again.
其他内容尚未解析，不会作为正文或语义查询。=The remaining description has not been parsed and will not be used for content or semantic search.
记住我的选择=Remember my choice
可在偏好设置中恢复关闭时询问。=You can restore the close prompt in Preferences.
标签浮窗开关快捷键=Toggle tag palette shortcut
按一次打开，再按一次关闭；软件在后台时也可使用=Press to open, press again to close; also works in the background
关闭主窗口时=When closing the main window
已记住：后台运行=Remembered: run in background
已记住：退出软件=Remembered: quit application
每次询问退出或后台运行=Ask each time whether to quit or run in the background
恢复关闭时询问=Restore close prompt
关闭拾签=Close Tagrove
是否退出软件？=Quit the application?
选择后台运行后，标签浮窗、全局快捷键和后台任务仍可使用。右键系统托盘图标可退出。=Keep running in the background to use the tag palette, global shortcut, and background tasks. Right-click the system tray icon to quit.
退出软件=Quit application
打开标签浮窗快捷键=Open tag palette shortcut
全局生效，软件在后台时也能打开浮窗=Works globally, including while the app runs in the background
请按 Ctrl 或 Alt 加字母、数字或功能键=Press Ctrl or Alt plus a letter, number, or function key
请按新的组合键=Press a new shortcut
点击输入框修改，Esc 取消=Click to change; Esc to cancel
停用快捷键=Disable shortcut
快捷键与后台运行=Shortcuts and background mode
关闭主窗口时可选择后台运行；右键系统托盘图标可打开主窗口、标签浮窗或退出软件。=When closing the main window, you can keep the app running in the background. Right-click the system tray icon to open the workspace or tag palette, or quit.
全部标签=All tags
任一标签=Any tag
关闭分类菜单=Close group menu
分类操作=Group actions
重命名分类=Rename group
分类名称已更新=Group renamed
Office 预览模式=Office preview mode
网页预览模式=Web preview mode
重试网页=Retry website
安装增强组件=Install enhanced component
正在生成原排版预览…=Generating original-layout preview…
请先选择可用预览引擎=Select an available preview engine first
增强组件=Enhanced component
在浏览器中打开=Open in browser
在线网页=Live website
阅读副本=Reading copy
后退=Back
前进=Forward
刷新网页=Reload website
内容预览=Content preview
原排版=Original layout
预览引擎=Preview engine
Office 预览引擎=Office preview engines
未检测到可用引擎=No engine detected
检测引擎=Detect engines
正在检测本机预览引擎…=Detecting installed preview engines…
未检测到可用预览引擎。安装 Microsoft Office、WPS Office 或 LibreOffice 后重新检测。=No preview engine detected. Install Microsoft Office, WPS Office or LibreOffice and detect again.
按需安装增强预览组件=Install enhanced preview component
采集来源=Capture source
采集类型=Capture type
网页图片=Web image
未保存=Unsaved
正在保存正文，请稍后关闭=Content is being saved. Wait before closing.
正文尚未保存=Unsaved content
全部采集类型=All capture types
来源网站域名=Source website domain
来源网站，如 example.com=Source website, e.g. example.com
网页阅读模式=Web reading mode
原始采集=Original capture
阅读标题=Reading title
阅读正文=Reading text
仅修改阅读副本，原始摘录和来源保持不变。草稿在退出前请保存。=Only the reading copy changes. Original capture and source are preserved. Save drafts before exiting.
资料已变化；草稿已保留，请重新读取后核对=This item changed. Your draft is preserved; reload and review before saving.
阅读副本已修改=Reading copy modified
恢复原始采集=Restore original capture
处理阅读副本=Manage reading copy
重新读取会放弃未保存草稿；恢复原始采集也会移除已保存的阅读副本。=Reload discards unsaved drafts. Restoring the original also removes the saved reading copy.
未保存的阅读草稿=Unsaved reading draft
下一处命中=Next match
已保存网页阅读副本「{0}」=Saved web reading copy “{0}”
时间=Time
链接已复制=Link copied
修改／采集时间=Modified / captured time
资料描述文件大小=Item descriptor size
网页资料通过来源链接访问=Web items are accessed through their source links
浏览器采集=Browser capture
Chrome 扩展连接=Chrome extension connection
主动保存网页链接和文字摘录；桌面未运行时留在浏览器队列。=Save links and excerpts explicitly; queue them in this browser while the desktop app is closed.
断开连接=Disconnect
连接 Chrome 扩展=Connect Chrome extension
已允许本机扩展采集，不会自动发送给 AI。启动 Chrome 并加载配套扩展后即可使用。=Local capture is enabled. Load the companion Chrome extension to use it. Captures are not automatically sent to AI.
尚未启用；扩展安装步骤见本版本使用说明。=Not enabled. See this version’s guide for extension setup.
扩展 ID=Extension ID
文字摘录=Text excerpt
网页链接=Web link
采集时间=Captured
已保存链接与来源信息，未下载网页正文。=Link and source saved; page content has not been downloaded.
网页资料=Web item
网页来源与摘录=Web source and excerpt
来源链接=Source link
本机资料描述文件=Local item descriptor
全部资料=All items
{0} 份资料={0} items
命中=Matched
语义补充=Semantic match
正文=Body text
第=Page
页=page
至=to
列=columns
个=items
行=rows
项=items
接受=Accept
拒绝=Reject
等待=Waiting
已选=Selected
返回=Back
确认=Confirm
收藏=Favorite
拾签=Tagrove
标签=Tags
筛选=Filter
可用=Available
排除=Exclude
名称=Name
升序=Ascending
降序=Descending
移除=Remove
任务=Tasks
失败=Failed
取消=Cancel
内容=Content
标注=Annotation
信息=Info
识别=Analyze
设置=Settings
备注=Notes
添加=Add
创建=Create
保存=Save
别名=Aliases
外观=Appearance
系统=System
浅色=Light
深色=Dark
舒展=Comfortable
紧凑=Compact
清理=Clean up
新增=Added
跳过=Skipped
阅读=Read
编辑=Edit
图片=Images
就绪=Ready
前移=Move earlier
后移=Move later
绿色=Green
蓝色=Blue
粉色=Pink
紫色=Purple
青色=Teal
源码=Source
大小=Size
完成=Done
关闭=Close
页：=Page:
页…=pages…
重试=Retry
启用=Enable
字符=characters
保护=Protected
包含=Include
不含=Exclude
不限=Any
排序=Sort
清除=Clear
重建=Rebuild
准备=Prepare
校验=Verify
恢复=Restore
暂停=Pause
还原=Reset
查看=View
撤销=Undo
暂不=Not now
个文件=files
上一页=Previous
下一页=Next
待整理=Inbox
文件夹=Folders
仅正文=Body only
相关度=Relevance
已了解=Got it
已选择=Selected
识别中=Analyzing
待保存=Unsaved
已保存=Saved
已存在=Already exists
保存中=Saving
琥珀色=Amber
已验证=Verified
待确认=Pending
未找到=Not found
旧目录=Old folder
新目录=New folder
已修复=Repaired
任务：=Task:
未开始=Not started
建立中=Building
已中断=Interrupted
已取消=Canceled
维 ·=dimensions ·
将发送=Will send
待生成=Pending
已缓存=Cached
生成中=Generating
未运行=Not running
次请求=requests
已收起=Collapsed
未分类=Uncategorized
合并后=After merging
个别名=aliases
已完成=Completed
进行中=In progress
未启用=Disabled
已暂停=Paused
处理中=Processing
个标签=tags
已导出=Exported
已导入=Imported
监听中=Watching
扫描中=Scanning
需检查=Needs review
待处理=To do
个条目=entries
条提示=notifications
最小化=Minimize
最大化=Maximize
返回选择=Back to selection
确认提交=Confirm
取消本页=Deselect page
选择本页=Select page
未知模型=Unknown model
当前任务=Current tasks
· 失败=· Failed
文本摘录=Text excerpt
图片预览=Image preview
请求超时=Request timeout
90 秒=90 seconds
清除选择=Clear selection
拒绝所选=Reject selected
接受所选=Accept selected
全部文件=All files
我的收藏=Favorites
最近加入=Recently added
需要关注=Needs attention
生成语义=Generate embeddings
取消收藏=Unfavorite
确认关联=Confirm link
移除记录=Remove record
重新读取=Reload
重新尝试=Try again
拖动窗口=Drag window
标签索引=Tag index
管理标签=Manage tags
普通标签=Regular tags
暂无标签=No tags
标签浮窗=Tag palette
偏好设置=Preferences
搜索文件=Search files
清空搜索=Clear search
智能补充=Semantic results
加入文件=Add files
选择文件=Choose files
文件布局=File layout
列表视图=List view
文件筛选=File filters
搜索范围=Search scope
仅文件名=File name only
文件类型=File type
近7天=Last 7 days
近30天=Last 30 days
请输入有效的正整数天数=Enter a valid positive whole number of days
自定义最近天数=Custom number of recent days
天=days
近=Last
已选 {0} 个={0} selected
展开全部=Show all
收起=Show less
左击包含 · 点 − 排除=Click to include · − to exclude
包含 {0} · 排除 {1}=Include {0} · Exclude {1}
清空=Clear
展开=Show more
点击标签包含，悬浮后点 − 排除=Click to include. Hover and click − to exclude.
重置筛选=Reset filters
正在统计匹配资料…=Counting matches…
暂时无法统计匹配资料=Match count unavailable
共 {0} 份资料符合当前条件={0} matching items
全部状态=All statuses
文件缺失=Missing
存储离线=Storage offline
访问异常=Access error
标签条件=Tag conditions
没有匹配的标签=No matching tags
查找标签=Find tags
修改时间=Modified
正在筛选=Filtering
清除条件=Clear filters
图片列数=Column count
文件排序=Sort files
加入时间=Date added
文件大小=File size
恢复提示=Recovery notice
加入完成=Files added
· 新增=· Added
查看详情=View details
新建标签=New tag
添加标签=Add tag
确认修改=Save changes
删除标签=Delete tag
后台任务=Background tasks
诊断报告=Diagnostics
服务地址=Service URL
模型名称=Model name
测试连接=Test connection
取消队列=Cancel queue
文件结果=File results
有迹可寻=Easy to find
批量标注=Batch annotation
文件详情=File details
打开文件=Open file
放大预览=Expand preview
复制路径=Copy path
重试识别=Retry analysis
批量识别=Batch analysis
重新识别=Analyze again
保存中…=Saving…
保存失败=Save failed
重试保存=Retry save
完整路径=Full path
未知类型=Unknown type
文件关联=File link
重新关联=Relink
标签名称=Tag name
使用说明=User guide
资料交接=File handoff
文件位置=File location
路径修复=Repair paths
本地存储=Local storage
预览缓存=Preview cache
文本内容=Text content
保留草稿=Keep draft
图片内容=Image content
导出位置=Export location
快速找回=Find it quickly
开始使用=Get started
暂不设置=Not now
取消置顶=Unpin window
操作记录=History
识别任务=Analysis tasks
AI 建议审核=AI suggestions
本地资料库=Local library
工作台=Workspace
瀑布流视图=Gallery view
撤销上一步=Undo last action
重新检查原文件状态=Check original files
刷新文件状态=Refresh file status
没有可撤销的操作=Nothing to undo
展开左侧菜单=Expand sidebar
收拢左侧菜单=Collapse sidebar
最小化窗口=Minimize window
最大化窗口=Maximize window
关闭窗口=Close window
还原窗口=Restore window
导出资料包=Export package
管理集合=Manage collections
保存筛选=Save filter
保存集合=Save collection
保存筛选集合=Save collection
编辑筛选集合=Edit collection
管理筛选集合=Manage collections
筛选集合名称=Collection name
筛选详情=Filter details
关闭筛选详情=Close filter details
返回筛选详情=Back to filter details
看板视图=Board view
已整理=Organized
暂无资料=No items
调整浮栏高度=Adjust floating panel height
拖动调节高度，双击恢复自动高度=Drag to adjust height. Double-click to restore automatic height.
收起全部节点=Collapse all nodes
文件范围=Files
搜索文字=Search text
标签匹配=Tag matching
包含标签=Include tags
排除标签=Exclude tags
文件状态=File status
文件目录=Folder
时间范围=Date range
不限标签=Any tags
满足任一标签=Match any tag
满足任意标签=Match any tag
满足全部标签=Match all tags
名称、标签、备注与正文=Names, tags, notes and content
名称、标签与备注=Names, tags and notes
文件内容=File content
集合条件预览=Filter summary
暂无集合=No collections
已删除标签=Deleted tag
全部=All
文本=Text
其他=Other
文件夹标签=Folder tags
关闭文件详情=Close details
在文件夹中显示=Show in folder
复制文件路径=Copy file path
AI 识别=AI analysis
AI 重新识别=Analyze again with AI
仅在本机保存 · 自动保存备注=Local only · Notes save automatically
为什么保存这份文件？记下用途、想法或下一步。=Why keep this file? Add a purpose, idea or next step.
重新读取备注=Reload notes
放弃并关闭=Discard and close
添加标签悬浮按钮=Add tag
AI 自动标注已开启=AI auto-tagging is on
Ctrl 多选=Ctrl to multi-select
Space 预览=Space to preview
Ctrl A 全选 / 取消全选 · Ctrl Z 撤销=Ctrl A select / deselect all · Ctrl Z undo
常用标签=Favorite tags
查找常用标签=Find favorite tags
清除标签搜索=Clear tag search
打开工作台=Open workspace
关闭浮窗=Close palette
收起标签浮窗=Collapse palette
展开标签浮窗=Expand palette
管理标签分类=Manage tag groups
选择文件标注=Choose files to tag
拖动标签标注文件 · 九宫格编辑=Drag tags onto files · Use dots to edit
标签颜色=Tag color
自定义颜色=Custom color
确认颜色=Apply color
恢复默认=Reset to default
置顶=Always on top
取消浮窗置顶=Disable always on top
浮窗保持置顶=Keep palette on top
显示列数调节=Show column controls
显示瀑布流滑块和列数；隐藏后仍可用 Ctrl＋滚轮调节=Show the gallery slider and count. Ctrl + wheel still works when hidden.
文件卡片密度=Card density
调整浏览时的留白=Adjust spacing between files
跟随系统，或选择固定主题=Follow the system or choose a fixed appearance
查看使用说明=View user guide
查看文件导入、标签和资料交接的基本操作=Learn how to import, tag and hand off files
主题颜色=Accent color
界面语言=Interface language
绿色（默认）=Green (default)
石墨色=Graphite
不改变文件、标签名称或备注=File names, tags and notes stay unchanged
主题色同步到工作台与标签浮窗=Accent colors apply to the workspace and palette
搜索名称、标签或备注…=Search names, tags or notes…
搜索名称、标签、备注或文件内容…=Search names, tags, notes or file content…
展开搜索栏=Expand search
收起搜索栏=Collapse search
搜索文件 · Ctrl F=Search files · Ctrl F
文件搜索=File search
调整左侧菜单宽度=Resize sidebar
调整文件详情宽度=Resize details
拖动调整宽度；向左缩小可收起=Drag to resize; drag left to collapse
拖动调整详情宽度；双击恢复默认=Drag to resize details; double-click to reset
查看后台任务=View background tasks
内容缩放工具=Content zoom
内容缩放比例=Content zoom level
缩小内容=Zoom out
放大内容=Zoom in
缩小 · Ctrl＋滚轮=Zoom out · Ctrl + wheel
放大 · Ctrl＋滚轮=Zoom in · Ctrl + wheel
自动缩放=Automatic
实际大小=Actual size
适合页面=Fit page
适合宽度=Fit width
静态预览=Static preview
Office 本地预览=Local Office preview
Word 文档内容=Word document
PDF 连续阅读=Continuous PDF reading
工作表=Worksheet
未保存计算结果=No saved calculation result
无内容=No content
读取中…=Loading…
加载中…=Loading…
清空备注=Clear notes
标签匹配方式=Tag matching
文件状态筛选=File status filter
确认导出=Export
开始导出=Export
开始导入=Import
导入资料包=Import package
导出目录=Export folder
选择目录=Choose folder
交接范围=Handoff scope
包含原文件=Include original files
仅标注数据=Annotations only
核对集合目录=Check collection folder
修改条件=Edit filters
应用筛选=Apply filter
含子文件夹=Including subfolders
不含子文件夹=No subfolders
包含子文件夹=Include subfolders
AI 设置=AI settings
未启用 AI=AI is off
启用 AI 自动标注？=Enable AI auto-tagging?
快速上手拾签=Get started with Tagrove
没有待确认建议=No pending suggestions
新生成的 AI 建议会出现在这里。=New AI suggestions will appear here.
可继续搜索和手工标注，也可在偏好设置中启用 AI。=Keep searching and tagging manually, or enable AI in Preferences.
刷新审核列表=Refresh suggestions
搜索待确认建议=Search pending suggestions
搜索文件或建议标签=Search files or suggested tags
重试失败任务=Retry failed tasks
取消全部识别=Cancel all analysis
更新待确认的 AI 标签，保留手工、文件夹及已确认标签=Refresh pending AI tags while keeping manual, folder and accepted tags
语义检索=Semantic search
启用语义检索=Enable semantic search
测试向量服务=Test embedding service
向量模型=Embedding model
服务密钥=API key
密钥=API key
保存设置=Save settings
清理语义缓存=Clear semantic cache
清理缓存=Clear cache
建立正文索引=Build content index
正文索引=Content index
缓存状态=Cache status
生成失败=Generation failed
模型已变化=Model changed
正文已变化=Content changed
等待正文索引=Waiting for content index
无可用正文=No usable text
不支持正文=Text not supported
正文索引失败=Content index failed
有效缓存=Valid cache
缓存过期=Outdated cache
等待检查=Waiting for check
原文件不可用=Original file unavailable
预览所选范围=Preview selected scope
预览失败与中断项=Preview failed and interrupted items
仅补齐缺失=Fill missing only
补齐缺失并更新变化=Fill missing and update changed
重新生成所选文件=Regenerate selected files
语义处理方式=Semantic processing
本次范围=Current scope
生成所选=Generate selected
确认生成=Generate
稍后生成=Later
暂不生成=Not now
删除分类=Delete group
创建分类=Create group
分类名称=Group name
新分类名称=New group name
管理分类=Manage groups
管理分类与标签归属=Manage groups and membership
分类与标签归属=Groups and membership
新建分类=New group
重命名=Rename
编辑标签=Edit tag
合并标签=Merge tags
合并到=Merge into
选择目标标签=Choose target tag
确认合并=Merge
标签别名=Tag aliases
保存别名=Save aliases
导出标签文件=Export tagged files
删除=Delete
默认=Default
未选择=Not selected
本机备份=Local backup
创建备份=Create backup
恢复备份=Restore backup
查看数据目录=Open data folder
打开数据目录=Open data folder
清理预览缓存=Clear preview cache
导出诊断报告=Export diagnostics
导入文件夹=Import folder
选择文件夹=Choose folder
监听文件夹=Watched folders
目录监听=Folder watching
添加监听=Add watched folder
暂停监听=Pause watching
继续监听=Resume watching
检查状态=Check status
重新扫描=Scan again
扫描预览=Preview scan
确认修复=Confirm repair
选择新目录=Choose new folder
原文件=Original file
当前路径=Current path
新路径=New path
路径映射=Path mapping
读取失败=Read failed
预览失败=Preview failed
预览暂不可用=Preview unavailable
不支持预览=Preview not supported
打开原文件=Open original file
关闭对话框=Close dialog
关闭通知=Dismiss notification
最近操作提示=Recent actions
AI 标注已更新=AI tags updated
此集合引用的标签已删除，请重新保存筛选条件。=A tag in this collection was deleted. Save the filter again.
已存在同名筛选集合=A collection with this name already exists.
例如：待处理的设计资料=For example: Design references to review
预览=Preview
原始文件=Original file
加入资料库=Add to library
本地保存=Saved locally
取消操作=Cancel action
确认删除=Delete
空=Empty
文件名=File name
标签排序=Tag order
预览文件=Preview file
添加分类=Add group
暂无记录=No records
搜索记录=Search history
包含=Include
`
    .trim()
    .split("\n")
    .filter((line) => line.includes("="))
    .map((line) => {
      const at = line.indexOf("=");
      return [line.slice(0, at), line.slice(at + 1)];
    }),
);
Object.assign(
  english,
  Object.fromEntries(
    `
未提交任何更改，请重新选择后预览=No changes submitted. Select again and preview.
清除选择并刷新=Clear selection and refresh
审核更改预览=Preview review changes
个建议 ·=suggestions ·
手工、文件夹和已确认标签保留。=Manual, folder and accepted tags are kept.
正在提交…=Submitting…
{0} 个文件 · {1} 个建议={0} files · {1} suggestions
正在读取…=Loading…
没有匹配的建议=No matching suggestions
审核操作记录=Review history
暂无批量审核记录=No batch review history
{0} {1} 个建议={0} {1} suggestions
· 生成于=· Generated
AI 识别任务=AI analysis tasks
· 处理中=· Processing
· 暂不支持=· Not supported
最多 12,000 字符=Up to 12,000 characters
编码后最多 12 MiB=Up to 12 MiB after encoding
PDF / Office 源文件=PDF / Office source files
确认重试失败任务=Confirm retry
重试失败任务 (=Retry failed tasks (
资料库暂时无法打开=Library unavailable
正在打开你的文件工作台…=Opening your workspace…
撤销：{0}=Undo: {0}
工作台导航=Workspace navigation
展开标签索引=Expand tag index
编辑标签{0}=Edit tag {0}
重命名标签=Rename tag
搜索资料、标签、或用自然语言筛选…=Search files, tags, or filter in natural language…
搜索名称、标签、备注或文件正文…=Search names, tags, notes or content…
查找筛选标签=Find filter tags
点击名称包含，点击 − 排除=Click a name to include; click − to exclude
排除{0}=Exclude {0}
修改起始日期=Change start date
修改结束日期=Change end date
限定文件夹=Limit to folder
清除目录筛选=Clear folder filter
包含子目录=Include subfolders
正文索引未开启，仅搜索文件信息=Content index is off; searching file information only
已含智能补充=Semantic results included
已选 {0} 项={0} selected
{0} 份文件={0} files
瀑布流列数=Gallery columns
语义相关度=Semantic relevance
切换排序方向=Reverse sort order
正在加入 · 已处理=Importing · Processed
已停止加入=Import stopped
为 {0} 个文件添加标签=Tag {0} files
松手，加入文件库=Drop to add to library
原文件不移动，标注留在拾签=Original files stay in place; annotations stay in Tagrove
文件加入详情=Import details
PDF · 本地只读预览=PDF · Local read-only preview
文件夹自动标签=Automatic folder tags
导入时使用所在文件夹名称作为标签=Use the parent folder name as a tag on import
为已有文件补齐标签=Add folder tags to existing files
AI 自动标注=AI auto-tagging
正在读取设置…=Loading settings…
AI 服务地址=AI service URL
AI 模型名称=AI model name
已加密保存，留空保持不变=Encrypted and saved; leave blank to keep
本地服务无需密钥时可留空=Leave blank if your local service needs no key
清除已保存的密钥=Clear saved key
保存并继续=Save and continue
保存 AI 设置=Save AI settings
· 已完成=· Done
· 未支持=· Unsupported
这里还没有符合条件的文件=No files match these conditions
给文件一个被找到的理由=Give files a way to be found
把图片、文档和灵感留在原来的位置，=Keep images, documents and ideas in their original locations.
用标签串起它们的用途。=Connect their uses with tags.
清除筛选条件=Clear filters
加入第一份文件=Add your first file
也可以将文件或文件夹拖入窗口=You can also drop files or folders here
加载更多 · 已显示=Load more · Showing
创建“=Create “
输入标签名称，按 Enter 创建=Enter a tag name and press Enter to create
选择文件查看内容=Select a file to view its content
重新关联文件=Relink file
标签将应用到全部所选文件=Tags apply to all selected files
部分文件由 AI 标注=Some files have AI tags
确认AI标签{0}=Accept AI tag {0}
确认后，重新识别也会保留此标签=Accepted tags are kept when analyzing again
将{0}添加到全部=Add {0} to all
移除标签{0}=Remove tag {0}
应用到 {0} 个所选文件=Apply to {0} selected files
新建到标签库=Create in tag library
搜索或新建标签=Find or create a tag
新标签名称=New tag name
输入名称即可新建并标注=Enter a name to create and apply
已对应标签「=Linked to tag “
重命名会同步到所有关联文件=Renaming updates all linked files
标签新名称=New tag name
确认重命名=Confirm rename
取消重命名=Cancel rename
重命名{0}=Rename {0}
管理{0}的别名=Manage aliases for {0}
文件夹标签不设置别名=Folder tags do not have aliases
规范名称与别名{0}=Canonical name and aliases{0}
合并{0}=Merge {0}
文件夹标签不能合并=Folder tags cannot be merged
合并到其他标签=Merge into another tag
导出此标签的文件=Export files with this tag
导出标签{0}的文件=Export files tagged {0}
删除{0}=Delete {0}
文件夹监听=Folder watching
管理监听目录=Manage watched folders
修复文件路径=Repair file paths
备份与恢复=Backup and restore
导出标注备份=Export annotation backup
从备份恢复=Restore from backup
恢复前会自动保存当前库的备份。=The current library is backed up before restoring.
本地优先 · 无需账号=Local first · No account needed
预览诊断报告=Preview diagnostics
任务已取消，已加入的文件保留。=Task canceled; imported files are kept.
加入完成。原文件保持在原位置。=Import complete; original files remain in place.
重试失败项=Retry failed items
本次最多重试已记录的=This retry includes up to
个路径，其余请重新选择来源文件夹。=recorded paths. Choose the source folder again for the rest.
Markdown 内容=Markdown content
Markdown 阅读模式=Markdown reading mode
Markdown · 阅读=Markdown · Read
文本 · UTF-8=Text · UTF-8
未保存 · 修改原文件=Unsaved · Edits the original file
重新读取会放弃当前草稿。=Reloading discards the current draft.
放弃草稿并重新读取=Discard draft and reload
Markdown 源码=Markdown source
Markdown 阅读内容=Markdown rendered content
图片缩放画布=Image zoom canvas
PowerPoint 内容=PowerPoint content
上一张幻灯片=Previous slide
下一张幻灯片=Next slide
此页没有可显示的文字或图片=No text or images to display on this slide
部分图片暂不支持预览=Some images cannot be previewed
 · 仅显示前 200 页= · First 200 pages only
选择或粘贴文件夹路径=Choose or paste a folder path
选择导出文件夹=Choose export folder
正在复制，请稍候…=Copying…
导出文件夹=Export folder
已导出 {0} 个文件=Exported {0} files
查看未导出的文件=View files not exported
完整记录见文件夹内的导出清单。=See the export manifest in the folder for full details.
打开文件夹=Open folder
{0}的全部标签=All tags for {0}
四步开始整理，让资料更容易被找到。=Four steps to organize your files and find them again.
设置 AI 自动标注=Configure AI auto-tagging
保持当前设置=Keep current settings
设置 AI=Configure AI
置顶浮窗=Keep palette on top
标签：{0}=Tag: {0}
拖动「{0}」到文件=Drag “{0}” onto a file
管理标签{0}=Manage tag {0}
点击管理标签；清空搜索后可拖动排序=Click to manage; clear the search to reorder by dragging
点击管理 · 拖动排序=Click to manage · Drag to reorder
添加常用标签，开始标注=Add favorite tags to start tagging
正在处理…=Processing…
移到文件上松手 · Esc 取消=Drop onto a file · Esc to cancel
放到标签上完成标注=Drop onto a tag to apply it
关闭标签菜单=Close tag menu
标签{0}的操作=Actions for tag {0}
修改名称=Rename
设置颜色=Set color
移动到分类=Move to group
从浮窗移除=Remove from palette
删除「=Delete “
」及其=” and its
个文件关联、=file links and
个别名？原文件保留。=aliases? Original files are kept.
设置标签颜色=Set tag color
常用标签颜色=Preset tag colors
自定义标签颜色=Custom tag color
保存颜色=Save color
最近三步操作=Last three actions
撤销此操作=Undo this action
此步骤当前不可撤销=This action cannot currently be undone
调整标签浮窗大小=Resize tag palette
拖动调整浮窗大小=Drag to resize the palette
HTML 本地预览=Local HTML preview
HTML 预览工具=HTML preview tools
HTML 阅读模式=HTML reading mode
脚本和外部资源已禁用=Scripts and external resources are disabled
可以使用下方按钮打开原文件=Use the button below to open the original file
正在读取 HTML…=Loading HTML…
HTML 静态页面=Static HTML page
调整{0}列宽=Resize {0} column
拖动调整列宽；双击恢复默认=Drag to resize; double-click to reset
文件名称=File name
未找到可显示的段落=No paragraphs to display
工作表内容=Worksheet content
空工作表=Empty worksheet
Office 预览工具=Office preview tools
选择工作表=Choose worksheet
内容预览=Content preview
段落、图片与列表 · 只读=Paragraphs, images and lists · Read-only
命中位置：=Match:
返回命中位置=Return to match
正在读取文档…=Loading document…
记录中的原目录；不存在时也可以填写=Original folder in the records; it need not still exist
现在存放这些文件的目录=Folder where these files are now stored
选择旧目录=Choose old folder
扫描匹配=Find matches
取消扫描=Cancel scan
正在扫描与核对…=Scanning and checking…
正在重新核对并修复…=Rechecking and repairing…
条记录 · 已选=records · Selected
路径匹配结果=Path matches
全部结果=All results
仅选择已验证=Select verified only
取消选择=Deselect
路径匹配列表=Path match list
新位置：{0}=New location: {0}
暂不修复=Skip repair
确认候选：{0}=Confirm candidate: {0}
我已核对此文件，确认关联=I checked this file; confirm link
此分类没有结果=No results in this category
同步目录筛选条件=Update folder filters
（含 {0} 个保存筛选）=(including {0} saved filters)
个文件路径=file paths
已同步 {0} 个保存筛选=Updated {0} saved filters
标注、备注与收藏保留=Tags, notes and favorites are kept
正在修复…=Repairing…
修复 {0} 项=Repair {0} items
PDF 第 {0} 页=PDF page {0}
重试此页=Retry this page
正在渲染第=Rendering page
PDF 连续阅读器=Continuous PDF reader
PDF 阅读工具=PDF tools
搜索命中第 {0} 页=Match on page {0}
返回命中页=Return to matched page
PDF 页码=PDF page number
PDF 总页数=PDF page count
取消加载=Cancel loading
PDF 页面=PDF page
预览已取消=Preview canceled
重新加载=Reload
解锁阅读=Unlock
密码仅用于本次本地阅读=The password is used only for this local reading session
正在打开 PDF…=Opening PDF…
本地只读 · 最大 64 MiB=Local read-only · Up to 64 MiB
仅预览前 200 KiB=First 200 KiB only
无法预览=Cannot preview
使用默认程序打开以查看完整内容=Open with the default app to view the full file
{0}缩放工具={0} zoom tools
缩小{0}=Zoom out {0}
{0}缩放比例={0} zoom level
放大{0}=Zoom in {0}
AI 审核内容=AI review
语义检索设置=Semantic search settings
语义检索 · 可选=Semantic search · Optional
Embeddings 服务地址=Embeddings service URL
向量模型名称=Embedding model name
填写服务中已安装的模型名称=Enter a model installed on the service
API 密钥=API key
已保存；留空保留=Saved; leave blank to keep
本地服务可留空=May be blank for local services
单次建索引请求上限=Request limit per indexing run
相关度阈值（0～0.95）=Relevance threshold (0–0.95)
清除已保存的语义密钥=Clear saved semantic key
保存语义设置=Save semantic settings
预览发送范围=Preview sending scope
取消建立=Cancel indexing
正文可用=Text available
个 · 语义可用=items · Embeddings available
个 / 缓存=items / Cached
个 · 内容=items · Content
/ 32 MiB · 磁盘=/ 32 MiB · Disk
本轮完成=Completed this run
· 请求=· Requests
· 完成=· Completed
连接成功 ·=Connected ·
发送范围预览=Sending scope preview
次请求 · 尚待处理=requests · Pending
个 · 已缓存=items · Cached
个 · 本机复用=items · Reused locally
段 /=segments /
确认发送并建立=Send and index
确认清理=Clear cache
保留缓存=Keep cache
查找方式=Search method
自然语言筛选=Natural-language filter
想寻找什么内容？=What are you looking for?
描述筛选条件=Describe filter conditions
智能查找描述=Describe semantic search
处理中…=Processing…
发送查询并补充=Send query and add results
预览筛选条件=Preview filters
语义设置=Semantic settings
将替换当前筛选=Replaces current filters
确认应用这些条件=Apply these conditions
生成语义索引=Generate semantic index
只处理已选的=Only process the selected
启用正文索引=Enable content index
配置向量服务=Configure embedding service
新文件发送范围=New-file sending scope
次请求 · 已缓存=requests · Cached
个 · 待处理=items · Pending
确认范围并生成=Confirm scope and generate
语义索引与待处理文件=Semantic index and pending files
个 ·=items ·
正在生成=Generating
任务完成=Task complete
任务失败=Task failed
· 本次完成=· Completed this run
个 / 已发送=items / Sent
预览所选范围（=Preview selection (
预览失败与中断项（=Preview failed and interrupted (
取消生成=Cancel generation
待处理批次=Pending batches
全部批次=All batches
备份状态暂不可用：{0}=Backup status unavailable: {0}
正在读取备份状态…=Loading backup status…
最近{0}备份：{1}=Last {0} backup: {1}
尚未记录标注备份=No annotation backup recorded
诊断报告预览=Diagnostics preview
正在保存…=Saving…
导出当前诊断=Export diagnostics
诊断报告已保存=Diagnostics saved
规范名称与别名=Canonical name and aliases
规范名称=Canonical name
规范标签名称=Canonical tag name
别名变更预览=Alias change preview
个文件使用此标签=files use this tag
个别名 ·=aliases ·
个保存集合引用=saved collections reference it
正在核对…=Checking…
预览变更=Preview changes
分类{0}=Group {0}
标签分类=Tag groups
例如：学习=For example: Study
分类名称{0}=Group name {0}
保存分类{0}=Save group {0}
前移分类{0}=Move group {0} earlier
后移分类{0}=Move group {0} later
删除分类{0}=Delete group {0}
删除“=Delete “
”？标签将回到未分类。=”? Tags will return to Uncategorized.
确认删除分类=Delete group
标签归属=Tag membership
搜索待分类标签=Find tags to group
搜索普通标签=Search regular tags
所属分类=Group
保存分类=Save group
合并到标签=Merge into tag
正在核对关联…=Checking links…
个文件受影响=files affected
个文件已有目标标签，将去重=files already have the target tag; duplicates will be removed
个别名会归到「=aliases will move to “
请先创建另一个普通标签。=Create another regular tag first.
合并后移除「=After merging, remove “
重新核对=Check again
正在合并…=Merging…
保存的筛选集合=Saved filter collections
应用筛选{0}=Apply filter {0}
删除筛选{0}=Delete filter {0}
编辑集合{0}=Edit collection {0}
上移集合{0}=Move collection {0} up
下移集合{0}=Move collection {0} down
删除集合{0}=Delete collection {0}
AI 新建标签=New AI tag
AI 待确认=Pending AI tag
AI 新建=AI-created
根据文件所在的直接父文件夹自动添加=Added automatically from the direct parent folder
当前阶段进度=Current stage progress
{0} / {1} 个文件 · ={0} / {1} files ·
正在读取任务…=Loading tasks…
取消任务=Cancel task
文件加入=File import
停止加入=Stop import
个启用目录 · 待处理=enabled folders · Pending
· 本次加入=· Imported this run
AI 分析=AI analysis
取消等待与处理中的识别=Cancel queued and running analysis
最近资料包任务=Recent package tasks
本次运行，保留最近 12 项。=Last 12 tasks in this session.
打开接收文件夹=Open receiving folder
取消识别=Cancel analysis
相似度 {0}（非置信度）=Similarity {0} (not confidence)
 · 部分内容= · Partial content
关闭索引=Disable index
启用索引=Enable index
正在建立索引=Indexing
索引已就绪=Index ready
部分内容=Partial content
暂停索引=Pause indexing
继续索引=Resume indexing
重建索引=Rebuild index
每个文件读取前=Reading the first
；正文与规范化文本共=per file; text and normalized text total
清除正文索引=Clear content index
清除本机缓存的正文并关闭索引？=Clear cached text and disable the content index?
标签、备注和原文件会保留。=Tags, notes and original files are kept.
查看失败原因（最近 5 项）=View failures (last 5)
修复文件后可重建索引重试。=Repair files and rebuild the index to retry.
原文件、标签、备注与收藏一起交接。=Transfer originals, tags, notes and favorites together.
资料包范围=Package scope
资料包保存位置=Package save location
资料包文件=Package file
资料包路径=Package path
选择资料包=Choose package
校验并预览=Verify and preview
文件接收位置=Receiving location
资料包接收目录=Package receiving folder
选择资料包接收目录=Choose receiving folder
查看文件清单=View file manifest
（前 100 项）=(first 100 items)
 · 备注= · Notes
 · 收藏= · Favorites
查看文件=View files
· 已处理=· Processed
正在取消…=Canceling…
后台运行=Run in background
确认导入=Import
打开资料文件夹=Open library files folder
添加监听目录=Add watched folder
监听目录=Watched folder
选择监听目录=Choose watched folder
忽略规则=Ignore rules
允许此目录自动 AI 标注=Allow automatic AI tagging in this folder
取消编辑=Cancel edit
保存规则=Save rules
开始监听=Start watching
正在读取监听规则…=Loading watch rules…
仅此文件夹=This folder only
条忽略规则 · AI=ignore rules · AI
按全局设置=Use global settings
· 已加入=· Imported
· 改名=· Renamed
· 内容更新=· Content updated
· 缺失=· Missing
最近检查=Last checked
{0}监听 {1}={0} watching {1}
编辑监听 {0}=Edit watch {0}
移除监听 {0}=Remove watch {0}
移除监听=Remove watch
窗口控制=Window controls
请先撤销后续操作=Undo later actions first
备份与交接=Backup and handoff
点击“加入文件”，或把文件、文件夹拖入工作台。原文件留在原来的位置。=Click Add files or drop files and folders into the workspace. Originals stay in place.
选中文件添加标签，也可以打开标签浮窗，把标签拖到对应文件上。=Select files to add tags, or drag tags from the palette onto files.
用搜索和左侧标签筛选找资料。Ctrl 多选，Space 预览。=Find files with search and sidebar tags. Ctrl to multi-select, Space to preview.
资料包包含原文件和标注；标注备份不包含原文件。=Packages include originals and annotations. Annotation backups exclude originals.
`
      .trim()
      .split("\n")
      .map((line) => {
        const at = line.indexOf("=");
        return [line.slice(0, at), line.slice(at + 1)];
      }),
  ),
);
Object.assign(
  english,
  Object.fromEntries(
    `
按规则自动加入新文件，支持暂停与补扫=Automatically import matching files; pause or scan again at any time
文件夹移动、改名或换盘后重新定位文件=Relocate files after folders move, rename or change drives
清理后按需生成，标签和原文件不受影响=Regenerate previews as needed; tags and originals are unaffected
正在读取文件信息，缩略图会按需生成。=Reading file information; thumbnails are generated as needed.
已复制 {0} 个，失败 {1} 个=Copied {0}; failed {1}
合并范围（按原始单元格阅读）：{0}=Merged range (read as original cells): {0}
原文件没有搬动。可在当前会话中撤销。=Original files stay in place. Undo is available in this session.
例如：怎样准备 Agent 岗位面试=For example: How to prepare for an agent developer interview
已检测到 AI 配置，可以保留或调整。=AI configuration found. Keep or update it.
{0} 行 · {1} 列{2}{3}={0} rows · {1} columns{2}{3}
仅调整标签归属，文件上的标签保持不变。=Only tag groups change; tags on files stay unchanged.
按原文件夹归类复制，并加入当前资料库。=Copy into original folder groups and add to the current library.
选择或粘贴 .sqtagpack 路径=Choose or paste a .sqtagpack path
内容预览 · 不还原动画、图表及原始排版=Content preview · Animations, charts and original layouts are not reproduced
添加常用文件夹，新资料会自动进入工作台。=Add favorite folders to automatically import new files.
填写服务提供的模型名，图片识别需要视觉模型=Enter the service's model name; images require a vision model
个关联文件 · 复制到新文件夹，原文件保留=linked files · Copy to a new folder; originals are kept
包含 AI 标注，选中文件可确认或重新识别=Contains AI tags; select files to accept or analyze again
候选位置已关联其他记录，或内容／类型不符。=Candidate is linked to another record or has mismatched content/type.
需要先在本机建立正文索引，不发送模型请求。=Build the local content index first. No model request is sent.
暂无待处理记录。新加入的文件会在这里保留。=No pending records. Newly imported files will appear here.
允许 AI 在标签池没有合适标签时创建新标签=Allow AI to suggest new tags when the pool has no suitable match
正在调整标签顺序，松开保存，按 Esc 取消=Reordering tags; release to save or press Esc to cancel
目录条件会整体映射；未修复记录仍保留旧路径。=Folder filters are remapped; unrepaired records keep their old paths.
另一个语义任务正在处理，请等待完成后再确认。=Another semantic task is running. Wait before confirming.
分类只整理标签；删除分类后，标签回到未分类。=Groups organize tags only; deleting a group returns tags to Uncategorized.
个原文件缺失或变化，请刷新或重新关联后导出。=originals missing or changed; refresh or relink before exporting.
智能补充 · 明确发送查询，或预览自然语言筛选=Semantic results · Explicitly send a query or preview a natural-language filter
携带原文件、标签、备注与收藏，接收后直接使用。=Transfer originals, tags, notes and favorites for immediate use.
同名文件自动编号，未能复制的文件列入导出清单。=Duplicate file names are numbered; copy failures appear in the manifest.
语义检索未启用，请先配置可用的向量服务与模型。=Semantic search is off. Configure an embedding service and model first.
启用 AI 自动标注，允许向上述服务发送分析内容=Enable AI auto-tagging and allow analysis content to be sent to this service
备份包含标签、备注和文件位置。原文件需另行备份。=Backups include tags, notes and paths. Back up original files separately.
连续阅读 · 第 {0} 页 / 共 {1} 页=Continuous reading · Page {0} of {1}
用含义寻找相关内容；默认关闭，模型由你自行配置。=Find related content by meaning. Off by default; configure your own model.
清理派生向量和样本；原文件、标签和正文索引保留。=Clear derived vectors and samples; originals, tags and content index are kept.
」会在以下本机目录查找文件，请确认路径仍然适用。=” searches this local folder. Check that the path is still valid.
仅取消所选文件的任务；已发送的请求结束后丢弃结果=Cancel selected file tasks only; discard results of requests already sent
接受后移除 AI 标记，并将普通标签加入标签浮窗。=Accepting removes the AI mark and adds regular tags to the palette.
隐藏文件、系统文件、链接目录及应用自身数据会跳过。=Hidden/system files, linked folders and the app's own data are skipped.
提交时再次校验版本。批量审核没有撤销，操作记录会保留。=Versions are rechecked on submission. Batch review cannot be undone; history is kept.
保留本地搜索结果，补充含义相关的文件；相似度仅供参考。=Keep local search results and add semantically related files; similarity is a reference only.
报告仅包含版本、计数和任务状态，供你自行分享给开发者。=The report contains only versions, counts and task status for you to share with developers.
AI 可以稍后在偏好设置中配置；AI 建议标签需要你确认。=Configure AI later in Preferences. AI tag suggestions require your confirmation.
未找到可关联文件，保留原记录；也可从文件详情单独重新关联。=No matching file found; the record is kept. You can relink it in file details.
在本机解析筛选条件，核对后再应用。不会发送请求或修改文件。=Parse filters locally and check before applying. No request is sent and no file is changed.
例如：最近7天的 PDF，包含「参考素材」，排除「已完成」=For example: PDFs from the last 7 days, include “参考素材”, exclude “已完成”
文件关联与集合条件保持原标签 ID，浮窗同步显示规范名称。=File links and collections keep the tag ID; the palette shows the canonical name.
仅移除所选待确认标签，没有其他关联的 AI 标签会从标签库清理。=Remove selected pending tags only. Unused AI tags are removed from the tag pool.
重新读取已加入的文本、Office 和 PDF 文件并重建索引？=Reread imported text, Office and PDF files and rebuild the index?
文件夹改名、移动或换盘后，重新定位文件并保留标注。只更新拾签记录。=Relocate files after folder changes while keeping annotations. Only Tagrove records change.
没有可发送的文件：可能已有缓存、尚未完成正文索引，或格式暂不支持。=No files to send: they may be cached, waiting for indexing or unsupported.
搜索已加入的文本、Office 和 PDF 正文，内容保存在本机。=Search imported text, Office and PDF content, stored locally.
图片 384 MiB · 文档摘要 128 MiB，自动清理较旧缓存=Images 384 MiB · Document summaries 128 MiB; older caches are cleared automatically
填写服务信息并保存。需要自动识别时，请勾选启用 AI；也可以暂不设置。=Enter and save service details. Enable AI for automatic analysis, or skip for now.
每行一个别名，例如：\n学习资料\nLearning resources=One alias per line, for example:\n学习资料\nLearning resources
* 匹配任意字符，? 匹配单个字符；每行一条，匹配相对路径或文件／目录名。=* matches any characters, ? a single character. One rule per line; matches relative paths or file/folder names.
http://localhost:11434/v1 或 HTTPS 服务地址=http://localhost:11434/v1 or an HTTPS service URL
让 AI 分析新导入的图片和文档，优先匹配已有标签，并提出待确认的标签建议。=Let AI analyze newly imported images and documents, prefer existing tags and suggest tags for review.
普通标签、备注与收藏保留；文件夹标签按现有设置更新。可在工作台撤销本轮修复。=Keep regular tags, notes and favorites; update folder tags using current settings. This repair can be undone in the workspace.
语义检索尚未启用；可先使用自然语言筛选，或在偏好设置配置模型并手动建立索引。=Semantic search is off. Use natural-language filters, or configure a model and build an index in Preferences.
重新提交全部失败任务，每个文件一次请求。不会重试已取消、不支持或已完成的任务。=Retry all failed tasks with one request per file. Canceled, unsupported and completed tasks are not retried.
发送一次查询至 {0}，模型 {1}；翻页复用结果，10 分钟有效。筛选或资料变化后需重新发送。=Send one query to {0} using {1}. Pages reuse results for 10 minutes. Send again after filters or library data change.
最多 20 个别名。搜索或输入别名时使用同一个规范标签，文件上只显示规范名称。=Up to 20 aliases. Aliases resolve to the same canonical tag; files show only its canonical name.
」，保留目标标签。同步浮窗与保存的筛选；文件、备注和收藏保留。可在工作台撤销。=”; keep the target tag. Update palette and saved filters; files, notes and favorites are kept. Undo is available in the workspace.
原文件保留，不包含 AI 配置。单包最多 10,000 个文件 / 8 GB。=Originals are kept; AI settings are excluded. Up to 10,000 files / 8 GB per package.
优先匹配已有标签；没有合适标签时可以新建。所有 AI 标注带独立记号，确认后会保留。=Prefer existing tags; suggest new ones if needed. AI tags have a separate mark and are kept once accepted.
测试连接只在点击后发送一段合成文字，1 次请求，不读取文件或建立缓存；远程服务可能计费。=Connection testing sends synthetic text in one request only when clicked. It does not read files or build caches; remote services may charge.
默认关闭；勾选后仍需全局 AI 已启用。只对本规则新加入的文件应用，手工标注导入规则不变。=Off by default; global AI must also be enabled. Applies only to files newly imported by this rule; manual-tag imports are unchanged.
个文件（最多 500 个）。图片等没有可用正文的文件会跳过；未完成正文索引的文件需等待处理。=files (up to 500). Files without usable text, including images, are skipped; unfinished content indexing must complete first.
取消后不再接收任务结果；已经发送的请求可能仍计费。未启用 AI 时不会发送请求，已有建议仍可审核。=Canceling discards task results; requests already sent may still be charged. No requests are sent with AI off; existing suggestions can still be reviewed.
自动加入符合规则的现有及新增文件；文件删除或离线时保留标注。约每 5 秒检查，等待文件稳定后加入。=Import matching existing and new files automatically. Keep annotations if files disappear or go offline. Check about every 5 seconds and wait for stable files.
启用后，识别内容会发送到你配置的 AI 服务，远程服务可能收费。暂不设置也能使用手工标注、搜索和标签浮窗。=When enabled, analysis content is sent to your AI service, which may charge. Manual tagging, search and the palette work without AI.
例如「素材 / 海报 / 封面.png」添加「海报」。同名标签会复用；递归导入时采用每个文件的直接父文件夹。=For “Assets / Posters / Cover.png”, add “Posters”. Reuse matching tags; recursive imports use each file's direct parent folder.
{0}支持内嵌 PNG／JPEG／WebP 图片和常见列表；不还原分页、文本框与复杂排版。完整效果请打开原文件。={0}Supports embedded PNG/JPEG/WebP images and common lists; pagination, text boxes and complex layouts are not reproduced. Open the original for full fidelity.
本机保留最近 50 批，达到 6 MiB 时提前清理旧记录；随标注备份保存。记录反映操作时的名称，不提供跨会话撤销。=Keep the latest 50 batches locally, clearing older records at 6 MiB. Included in annotation backups. Names reflect the time of action; undo does not span sessions.
每个文件一次请求，串行处理。每次手动加入最多 1000 个文件，每个文件最多 5 个建议；费用由配置的模型服务计算。=One request per file, processed serially. Up to 1,000 files per manual import and 5 suggestions per file; pricing is set by your model service.
同名标签复用；已有文件、备注与收藏保留。待确认 AI 标签继续待确认，导入不会触发 AI 识别。同一资料包只能导入一次。=Reuse matching tags and keep existing files, notes and favorites. Pending AI tags remain pending; imports do not trigger AI analysis. Each package can be imported once.
暂停与移除监听均保留已导入文件和标注。应用关闭后不监听，下次启动补扫；统计为本次运行。跨盘或不确定的移动请使用路径修复。=Pausing or removing a watch keeps imported files and tags. Watching stops when the app closes and scans again on startup; counts are per session. Use path repair for cross-drive or uncertain moves.
导入提示消失后仍可在这里处理；重启保留记录，不自动发送请求。最多保留最近 2,000 个文件，每次选择不超过 500 个。=Process imports here after the toast disappears. Records survive restart; no requests are sent automatically. Keep up to 2,000 recent files; select up to 500 at once.
我确认向此服务发送正文样本和搜索文字。每文件最多 3 段，每段 1000 字符；不自动发送文件名、路径或标签。服务可能收费。=I allow text samples and search queries to be sent to this service. Up to 3 samples of 1,000 characters per file; no automatic sending of file names, paths or tags. Charges may apply.
兼容 Chat Completions 接口。密钥按当前 Windows 用户加密，不进入标注备份；更换服务地址需要重新填写密钥。=Compatible with Chat Completions. Keys are encrypted for the current Windows user and excluded from annotation backups. Enter a new key when changing the service URL.
启用后，新导入图片的预览，或文档最多 12,000 字符的摘录，会连同文件名和已有标签池发送到上方服务。远程服务可能计费；使用本机模型时，请填写本机服务地址。=When enabled, send previews of new images or document excerpts up to 12,000 characters, along with file names and the existing tag pool, to this service. Remote services may charge; use a local URL for a local model.
支持常见日期、数字、百分比和货币格式；不支持的格式保留原始值。公式使用保存结果；图表、合并布局尚未还原。最多 10,000 行、100 列、100,000 单元格。=Supports common dates, numbers, percentages and currency formats; unsupported formats show raw values. Formulas use saved results; charts and merged layouts are not reproduced. Up to 10,000 rows, 100 columns and 100,000 cells.
支持 JPEG、PNG、WebP、纯文本、可提取文字的 PDF、DOCX、XLSX 和 PPTX。扫描 PDF、旧版 Office 和其他格式会显示未支持，不会凭文件名猜标签。=Supports JPEG, PNG, WebP, plain text, text-based PDF, DOCX, XLSX and PPTX. Scanned PDFs, legacy Office and other formats are unsupported; tags are not guessed from file names.
仅使用最新 500 个已完成正文索引的文件，向量最多 2048 维。手动建立；取消后丢弃迟到结果，已发送请求仍可能计费。关闭、重启与精确搜索不会调用服务。语义缓存不随资料包或备份迁移。=Use the latest 500 content-indexed files, with up to 2,048 vector dimensions. Build manually; canceled late results are discarded, but sent requests may be charged. Closing, restarting and exact search do not call the service. Semantic caches are not transferred in packages or backups.
确认后向上述服务发送所列正文样本，远程服务可能计费。请求上限与语义缓存预算沿用偏好设置；此次不会处理资料库内其他文件。内容样本未变时在本机复用，不发送请求；重新生成会再次发送所选正文。=After confirmation, send the listed text samples to the service; charges may apply. Use request limits and semantic cache budgets from Preferences. Other library files are excluded. Unchanged samples are reused locally without requests; regeneration sends selected text again.
。Office 每文件最多提取 2 MiB 正文、20,000 个位置；DOCX／XLSX 源文件上限 32 MiB，CSV／TSV 上限 8 MiB。公式只读已保存的原始结果。PDF 源文件上限 32 MiB，最多前 500 页、单页 256 KiB、正文合计 2 MiB；扫描件暂不支持 OCR，加密 PDF 不索引。=. Extract up to 2 MiB of Office text and 20,000 positions per file. DOCX/XLSX sources: 32 MiB; CSV/TSV: 8 MiB. Read saved formula results only. PDF sources: 32 MiB, first 500 pages, 256 KiB per page and 2 MiB text in total. No OCR for scans or indexing of encrypted PDFs.
`
      .trim()
      .split("\n")
      .map((line) => {
        const at = line.indexOf("=");
        return [line.slice(0, at), line.slice(at + 1)];
      }),
  ),
);
english["{0}\n原始值：{1}{2}{3}"] = "{0}\nRaw value: {1}{2}{3}";

english[String.raw`每行一个别名，例如：\n学习资料\nLearning resources`] =
  "One alias per line, e.g. Study materials / Learning resources";
Object.assign(english, {
  "等待 AI 分析": "Waiting for AI analysis",
  "AI 分析完成": "AI analysis complete",
  "AI 分析失败，可重新识别": "AI analysis failed; retry available",
  暂不支持此文件内容: "This file content is not supported",
  "AI 分析已取消": "AI analysis canceled",
  "空闲时预加载预览": "Preload previews while idle",
  "优先准备可见文件的右侧内容，滚动后稍候继续；慢盘或低内存时可关闭。": "Prepare visible files for the inspector while idle; pause after scrolling. Turn off for slow disks or limited memory.",
  "不启动外部 Office 转换或在线网页；较大文件仍在打开时读取。": "Does not start external Office conversion or online pages. Larger files load when opened.",
});

// v0.5.8 application-owned dynamic copy; values remain untouched.
Object.assign(english, {
  "已加入 {0} 个文件，生成语义索引？":
    "Added {0} files. Generate semantic indexes?",
  "加入已取消，已完成的内容已保留":
    "Import canceled; completed changes were kept",
  "已加入 {0} 个文件{1}": "Added {0} files{1}",
  "，{0} 个失败": ", {0} failed",
  "已添加「{0}」 · {1}{2}{3}": "Added “{0}” · {1}{2}{3}",
  "等 {0} 个文件": "and {0} files in total",
  "，加入 {0} 个文件": ", imported {0} files",
  "后台任务尚未结束，请等待完成，或取消后退出":
    "Background tasks are still running. Wait or cancel them before exiting.",
  "正在保存 Markdown 文件，请稍后关闭":
    "Saving Markdown. Please wait before closing.",
  "Markdown 尚未保存": "Unsaved Markdown changes",
  "以下文件有未保存内容：{0}。关闭将放弃这些草稿。":
    "These files have unsaved changes: {0}. Closing will discard these drafts.",
  "后台任务尚未结束，请等待完成，或在任务面板取消后退出":
    "Background tasks are still running. Wait, or cancel them in Tasks before exiting.",
  加入任务尚未完成: "Import is still running",
  "关闭后会停止继续加入，已经加入的文件会保留。":
    "Closing stops the import. Files already imported will be kept.",
  停止并退出: "Stop and exit",
  "备注尚未保存：{0}": "Note has not been saved: {0}",
  "保留草稿并退出？": "Keep drafts and exit?",
  "数据库中的旧备注会保留，新内容已保存在本机草稿中，下次启动时可以继续保存。":
    "Saved notes remain in the database. New content is kept in local drafts and can be saved next time.",
  保留草稿并退出: "Keep drafts and exit",
  "{0} 个文件": "{0} files",
  "{0}等 {1} 个文件": "{0} and {1} files in total",
  "为 {0} 添加标签 {1}": "Add tags {1} to {0}",
  "从 {0} 移除标签 {1}": "Remove tags {1} from {0}",
  "{0} {1}": "{0} {1}",
  "从资料库移除 {0}（原文件保留）":
    "Remove {0} from the library (original files are kept)",
  "删除标签「{0}」，移除 {1} 个文件的对应标签":
    "Delete tag “{0}” and remove its links from {1} files",
  "将标签「{0}」改为「{1}」，同步 {2} 个文件":
    "Rename tag “{0}” to “{1}” and update {2} files",
  "修复文件「{0}」的路径": "Repair the path for “{0}”",
  "创建标签「{0}」": "Create tag “{0}”",
  "为 {0}{1} 添加标签「{2}」": "Add tag “{2}” to {0}{1}",
  已撤销上一步操作: "Undid the last operation",
  选择要加入的文件夹: "Choose folders to import",
  选择要加入的文件: "Choose files to import",
  选择筛选目录: "Choose a folder to filter",
  "重新关联 {0}": "Relink {0}",
  "当前：{0}\n\n关联到：{1}\n\n此文件的标签、备注和收藏会保留。请确认这是同一份资料。":
    "Current: {0}\n\nRelink to: {1}\n\nTags, notes and favorites will be kept. Confirm this is the same material.",
  已重新关联文件: "File relinked",
  从文件库移除: "Remove from library",
  "移除所选的 {0} 个文件记录。原文件保留在原来的位置，可用“撤销”恢复记录。":
    "Remove the {0} selected file records. Original files stay in place. Undo can restore the records.",
  "偏好保存失败：{0}": "Could not save preferences: {0}",
  拾签标注备份: "Tagrove annotation backup",
  标注备份已导出: "Annotation backup exported",
  选择标注备份: "Choose an annotation backup",
  用备份恢复文件库: "Restore the library from a backup",
  "已验证备份完整性：{0} 个文件记录，{1} 个标签。\n\n恢复将替换当前标注库，并自动备份当前内容。原文件需仍在记录的位置。":
    "Backup integrity verified: {0} file records and {1} tags.\n\nRestoring replaces the current annotation library and backs it up first. Original files must still be in their recorded locations.",
  备份当前库并恢复: "Back up current library and restore",
  "恢复完成。恢复前的标注已保存在 {0}":
    "Restored. Previous annotations are backed up at {0}",
  "批量标注每次最多支持 1,000 个文件，请缩小筛选范围后全选":
    "Batch tagging supports up to 1,000 files. Narrow the filters before selecting all.",
  "文件列表已变化，请重新全选": "The file list changed. Select all again.",
  "文件列表已变化，结果超过 1,000 项，请缩小筛选范围":
    "The file list changed and exceeds 1,000 results. Narrow the filters.",
  "这会用数据库中的已保存内容替换当前草稿。":
    "This replaces the current draft with the note saved in the database.",
  正在检查文件位置与状态: "Checking file locations and status",
  "{0} 列": "{0} columns",
  "当前仅搜索文件名，可在筛选中扩大范围。":
    "Searching file names only. Expand the scope in Filters.",
  "仅搜索已完成索引的正文；扫描图片或超出索引范围的内容不参与。":
    "Only indexed document text is searched. Scanned images and content beyond the indexing limits are excluded.",
  "试试更短的关键词或标签；图片按名称、标签和备注查找，文档正文需要开启索引。":
    "Try shorter keywords or tags. Images are found by name, tags and notes; document text requires indexing.",
  路径已复制: "Path copied",
  "已保存 Markdown 文件「{0}」": "Saved Markdown file “{0}”",
  "已加入 AI 识别队列": "Added to the AI analysis queue",
  "已取消所选文件的 AI 任务": "Canceled AI tasks for the selected files",
  标签已接受并加入浮窗: "Tag accepted and added to the floating palette",
  "已创建标签「{0}」": "Created tag “{0}”",
  "已创建「{0}」": "Created “{0}”",
  "「{0}」将改为「{1}」，同步 {2} 个文件、{3} 个集合及标签浮窗；其余别名保留。":
    "Rename “{0}” to “{1}”, updating {2} files, {3} collections and the floating palette. Other aliases are kept.",
  "“{0}”关联了 {1} 个文件。删除会移除这些关联及 {2} 个别名，文件记录和备注会保留。":
    "“{0}” is linked to {1} files. Deleting it removes these links and {2} aliases. File records and notes are kept.",
  "已更新「{0}」的规范名称与别名":
    "Updated the canonical name and aliases for “{0}”",
  "标签已合并，关联文件已同步": "Tags merged; linked files updated",
  已开始为本次新文件生成语义索引:
    "Started semantic indexing for the newly imported files",
  预览缓存已清理: "Preview cache cleared",
  "已撤销：{0}": "Undid: {0}",
  "已为 {0} 添加「{1}」{2}": "Added “{1}” to {0}{2}",
  "，并加入文件库": " and imported into the library",
  "{0} 已有「{1}」": "{0} already has “{1}”",
  请将文件放到标签上: "Drop files onto a tag",
  "已添加「{0}」": "Added “{0}”",
  "已将「{0}」改为「{1}」": "Renamed “{0}” to “{1}”",
  "已删除「{0}」": "Deleted “{0}”",
  选择需要标注的文件: "Choose files to tag",
  标签顺序已保存: "Tag order saved",
  已撤销此操作: "Operation undone",
  "已从浮窗移除「{0}」": "Removed “{0}” from the floating palette",
  "已将「{0}」更新为「{1}」，别名同步":
    "Updated “{0}” to “{1}” and synchronized aliases",
  "已更新「{0}」颜色": "Updated the color of “{0}”",
  已恢复默认颜色: "Default color restored",
  "已导出「{0}」的 {1} 个文件": "Exported {1} files tagged “{0}”",
  "已{0} {1} 个建议": "{0}: {1} suggestions",
  未提供内容依据: "No content evidence provided",
  "{0} 个文件 · {1}": "{0} files · {1}",
  "已重新排队 {0} 个任务": "Requeued {0} tasks",
  已取消等待和进行中的任务: "Canceled queued and running tasks",
  新导入文件会获得所在文件夹的标签:
    "New files get a tag named after their parent folder",
  "已关闭；已有标签会保留": "Off; existing tags are kept",
  "已为 {0} 个文件补齐文件夹标签": "Added folder tags to {0} files",
  "AI 设置已保存，新导入文件按此设置处理；已有文件可在详情中重新识别":
    "AI settings saved. They apply to new imports; existing files can be analyzed again from Details.",
  "已取消队列；已发送的请求结束后会丢弃结果":
    "Queue canceled; results of requests already sent will be discarded",
  "试试其他关键词，或调整筛选条件。":
    "Try other keywords or adjust the filters.",
  "正在读取文件…": "Reading file…",
  "（空文件）": "(Empty file)",
  "幻灯片 {0} 图片 {1}": "Slide {0}, image {1}",
  "文件不可用，请重新关联": "File unavailable. Relink it to continue.",
  "此格式暂不支持内置预览，可在文件信息中打开原文件":
    "Built-in preview is unavailable for this format. Open the original file from Info.",
  选择标签文件导出位置: "Choose where to export tagged files",
  "引导状态未能保存，下次启动可能再次显示；文件和标签不受影响":
    "Could not save onboarding progress. It may appear again next time; files and tags are unaffected.",
  "{0} 像素": "{0} pixels",
  "列宽比例 {0}": "Column width ratio {0}",
  文档内嵌图片: "Embedded document image",
  "选择原目录（不存在时请手动填写）":
    "Choose the original folder (enter its path if it no longer exists)",
  选择新的文件目录: "Choose the new file folder",
  "第 {0} 页，共 {1} 页": "Page {0} of {1}",
  "密码不正确，请重试": "Incorrect password. Try again.",
  "此 PDF 需要密码": "This PDF requires a password",
  暂无文字摘要: "No text summary",
  "DeepSeek 官方当前未提供 Embeddings 接口。deepseek-flash 可用于 AI 标注；语义检索请改用向量服务和向量模型。":
    "This DeepSeek endpoint does not provide Embeddings. Use a vector service and an embedding model for semantic search; chat models belong in AI tagging.",
  "实际请求地址：{0}。请使用向量模型，对话模型不能用于此处。":
    "Request URL: {0}. Use an embedding model; chat models are not supported here.",
  "支持 OpenAI 兼容的 Embeddings 接口；可填写服务根地址、/v1 地址或完整 /embeddings 地址。":
    "Supports OpenAI-compatible Embeddings. Enter a service root, a /v1 URL, or a complete /embeddings URL.",
  "标签或条件已变化，请重新核对后应用":
    "Tags or conditions changed. Review them again before applying.",
  "{0} · 批次 {1}": "{0} · Batch {1}",
  保存诊断报告: "Save diagnostic report",
  "正在生成…": "Generating…",
  "松手添加「{0}」": "Release to add “{0}”",
  移到文件上: "Move over a file",
  "正在标注…": "Applying tag…",
  已有此标签: "Tag already present",
  "标注失败，请重试": "Tagging failed. Try again.",
  请放到具体文件上: "Drop onto a specific file",
  文件已有此标签: "File already has this tag",
  "{0}（{1}子文件夹）": "{0} ({1} subfolders)",
  "{0} 至 {1}": "{0} to {1}",
  "{0}{1}": "{0}{1}",
  " · {0}": " · {0}",
  "由 AI 新建，可在标签管理中重命名或删除":
    "Created by AI; rename or delete it in Manage tags",
  "AI 标注，待确认": "AI tag awaiting confirmation",
  资料包任务: "Transfer task",
  "AI 正在分析": "AI analysis in progress",
  "{0} 个 AI 标签待确认": "{0} AI tags awaiting confirmation",
  "等待 {0}": "Queued {0}",
  "处理中 {0}": "Processing {0}",
  "完成 {0}": "Completed {0}",
  "失败 {0}": "Failed {0}",
  "未支持 {0}": "Unsupported {0}",
  "已取消 {0}": "Canceled {0}",
  "待确认标签 {0}": "Pending tags {0}",
  保存资料包: "Save transfer package",
  拾签资料包: "Tagrove transfer package",
  选择接收文件的位置: "Choose where to receive the files",
  "所选 {0} 个文件": "{0} selected files",
});

Object.assign(english, {
  校验: "Validating",
  校验文件: "Verifying files",
  保存标注: "Saving annotations",
  打包文件: "Packing files",
  复制文件: "Copying files",
  准备: "Preparing",
  "发现尚未保存的备注草稿，请检查后保存":
    "An unsaved note draft was recovered. Review it before saving.",
  "本机草稿存储已满，请保持窗口打开直到备注保存成功":
    "Local draft storage is full. Keep this window open until the note is saved.",
});

english["{0}；{1}"] = "{0}; {1}";

Object.assign(english, {
  " · {0} 个": " · {0} aliases",
  "\n此显示格式暂不支持，保留原始值":
    "\nUnsupported display format; showing the raw value",
  "\n公式：={0}{1}": "\nFormula: ={0}{1}",
  "（无保存结果）": " (no saved result)",
  " · 内容已截取": " · Content truncated",
  " · {0} 处合并": " · {0} merged ranges",
  保护: "protection ",
});

Object.assign(english, {
  "荷叶绿（默认）": "Lotus Leaf (default)",
  群青: "Ultramarine",
  荷叶绿: "Lotus Leaf",
  "群青（默认）": "Ultramarine (default)",
  桔梗紫: "Bellflower",
  海棠红: "Begonia",
  金叶黄: "Golden Leaf",
  青灰: "Blue Gray",
  "年-月-日": "YYYY-MM-DD",
  "请输入有效日期：YYYY-MM-DD": "Enter a valid date: YYYY-MM-DD",
  "选择{0}": "Choose {0}",
  上个月: "Previous month",
  下个月: "Next month",
  月份: "Month",
  年份: "Year",
  清除日期: "Clear date",
  今天: "Today",
});

Object.assign(english, { 青碧: "Jade Teal", 赭石: "Ochre", 黛蓝: "Ink Blue" });

Object.assign(english, {
  "正在恢复阅读状态…": "Restoring reading state…",
  "阅读位置暂未保存，仅本次有效":
    "Reading position could not be saved; retained for this session only",
  "原文件已变化；草稿已保留，请核对后保存或重新读取":
    "The source file changed. Your draft is retained; review before saving or reload the file",
});

Object.assign(english, {
  本机注册正常: "Local registration is ready",
  "本机连接指向其他位置，可修复为当前程序":
    "The connection points elsewhere. Repair it to use this app",
  "程序或资料库位置已变化，请修复连接":
    "The app or library location changed. Repair the connection",
  尚未注册本机连接: "Local connection is not registered",
  修复连接: "Repair connection",
  移除本机连接: "Remove local connection",
  "修复会连接当前程序和资料库；移除仅清理本机连接，不删除资料或浏览器队列。":
    "Repair connects this app and library. Removal only clears the local connection, keeping your items and browser queue.",
});

Object.assign(english, {
  "保存网页链接、摘录或所选图片；桌面未运行时留在浏览器队列。":
    "Save links, excerpts or selected images; queue them in the browser while the desktop is closed.",
  打开来源网页: "Open source page",
  图片地址: "Image URL",
  实际下载地址: "Final download URL",
  图片尺寸: "Image dimensions",
  图片校验: "Image SHA-256",
});

Object.assign(english, {
  字体大小: "Font size",
  调整工作台和标签浮窗的界面文字大小:
    "Adjust interface text in the workspace and floating tags",
  较小: "Smaller",
  较大: "Larger",
  大: "Large",
  最大: "Largest",
});

Object.assign(english, {
  朱红: "Vermilion",
  苔黄绿: "Moss green",
  咖啡棕: "Cocoa brown",
  "已将「{0}」移到分类「{1}」": "Moved “{0}” to “{1}”",
  "点击管理 · 拖动排序或移到分类":
    "Click to manage · Drag to reorder or move to a category",
});

Object.assign(english, {
  标签拖放立体动效: "3D tag-drop feedback",
  "拖动标签经过文件时，卡片跟随鼠标轻微倾斜":
    "Gently tilt the target card as you drag a tag across it",
});

Object.assign(english, {
  开关设置必须为布尔值: "Switch settings must be true or false",
});

Object.assign(english, {
  浏览器: "Browser",
  选择采集浏览器: "Choose capture browser",
  "{0} 扩展连接": "{0} extension connection",
  "连接 {0} 扩展": "Connect {0} extension",
  暂停全部浏览器采集: "Pause capture in all browsers",
  "采集已启用；请在所选浏览器加载配套扩展。是否进行 AI 标注由标签选择和 AI 设置决定。":
    "Capture is enabled. Load the extension in the selected browser. AI tagging depends on your selected tags and AI settings.",
  "Chrome 与 Edge 分别连接；移除仅影响所选浏览器，暂停会同时影响两者。":
    "Chrome and Edge connect separately. Remove affects the selected browser; Pause affects both.",
  无法读取所选浏览器连接状态:
    "Cannot read the selected browser connection status",
});

Object.assign(english, {
  "引导状态未能保存，下次可能再次显示；资料不受影响。":
    "Could not save guide preferences. The guide may appear again; your library is unaffected.",
  "已验证扩展通信。暂时不可用时，可检查或修复本机连接。":
    "Extension communication has been verified. Check or repair the local connection if it becomes unavailable.",
  "本机连接已就绪。请在 Edge 扩展中点击“检查连接”，完成通信验证。":
    "The local connection is ready. Click Check connection in the Edge extension to verify communication.",
  "请先在下方连接或修复 Edge，再打开扩展检查连接。":
    "Connect or repair Edge below, then open the extension to check the connection.",
  已验证扩展通信: "Extension communication verified",
  安装与连接指南: "Installation and connection guide",
  将网页保存到拾签: "Save web references to Tagrove",
  "安装 Edge 扩展，即可保存网页、文字和图片，并在保存前选择标签。":
    "Install the Edge extension to save web pages, text and images, choosing tags before saving.",
  "前往 Edge 商店，由你确认安装扩展。":
    "Visit Edge Add-ons and confirm the extension installation.",
  "在下方启用或修复 Edge 本机连接。":
    "Enable or repair the local Edge connection below.",
  "点击浏览器工具栏中的拾签扩展，再点击“检查连接”。":
    "Open Tagrove in the browser toolbar, then click Check connection.",
  "安装 Edge 扩展": "Install Edge extension",
  检查连接: "Check connection",
  稍后: "Later",
  不再提醒: "Do not remind me again",
  "安装后，可在偏好设置的“浏览器采集”中完成连接；稍后设置也不影响本地整理。":
    "After installation, connect in Preferences → Browser capture. You can keep organizing local files and set this up later.",
  "尚未验证通信，不代表未安装。商店页面将在审核通过并上架后开放。":
    "Communication has not been verified; the extension may already be installed. The store page opens after approval and publication.",
  "采集已启用。请打开扩展检查连接；AI 标注由标签选择和 AI 设置决定。":
    "Capture is enabled. Open the extension to check the connection; AI tagging depends on your tags and AI settings.",
  "尚未启用。安装扩展后，点击连接以完成本机配置。":
    "Not enabled yet. After installing the extension, connect it to complete local setup.",
  "Chrome 商店版暂未发布；已有开发版可继续连接。":
    "The Chrome store edition is not available yet. Existing development builds can still connect.",
  "Chrome 商店版暂未发布，请使用本版本的开发者安装说明":
    "The Chrome store edition is not available yet. Follow this version's developer installation guide.",
});

Object.assign(english, {
  "{0} 到 {1}": "{0} to {1}",
  "{0} 需要 {1}": "{0} requires {1}",
  "{0} 项资料未附原件，{1} 条引用仅保留历史记录。": "Materials without originals ({0}) · Historical references ({1})",
  "{0}（已归档）": "{0} (archived)",
  "两个方案相对于共同基准没有变化。": "Both branches match the common baseline.",
  "主研究板": "Main board",
  "交接方案": "Share branch",
  "从分支移除": "Remove from branch",
  "从分支移除资料？": "Remove this material from the branch?",
  "位置 {0}, {1}，尺寸 {2} × {3}": "Position {0}, {1} · Size {2} × {3}",
  "保存取舍": "Save decision",
  "保存名称": "Save name",
  "保存资料判断": "Save material judgment",
  "修改": "Modified",
  "共同基准": "Common baseline",
  "关系": "Relation",
  "关联证据": "Link evidence",
  "冲突：{0}": "Conflict in {0}",
  "分支名称": "Branch name",
  "分支版本 {0}": "Branch version {0}",
  "分支资料": "Branch materials",
  "分支研究板名称": "Branch board title",
  "创建分支": "Create branch",
  "初始资料（已选 {0} 项）": "Starting materials ({0} selected)",
  "刷新方案": "Refresh branches",
  "加载更多方案": "Load more branches",
  "包含 {0} 个选中方案和 {1} 个所需祖先。": "Selected branches ({0}) · Required ancestors ({1})",
  "卡片": "Card",
  "历史引用": "Captured reference",
  "原件不可用": "Original unavailable",
  "参考或采用": "Reference or adopt",
  "双方一致": "Same result",
  "取舍": "Decision",
  "取舍会从当前分支移除。": "This decision will be removed from the current branch.",
  "取舍理由": "Reason",
  "取舍记录": "Decisions",
  "取舍说明": "Decision",
  "可从项目成员添加资料并记录用途。": "Add a project material to record how this branch uses it.",
  "合并后的变化": "Changes after merge",
  "合并所选变化": "Merge selected changes",
  "存在状态": "Whether it exists",
  "宽度": "Width",
  "将此卡片移到顶层": "Move this card to the top level",
  "将移除此项": "This item will be removed",
  "已合并所选变化": "Selected changes merged",
  "已撤回合并": "Merge undone",
  "引用": "Reference",
  "引用版本已更新": "Reference version has changed",
  "归档分支": "Archive branch",
  "当前没有可随附的原件。": "No originals are available to attach.",
  "恢复分支": "Restore branch",
  "撤回合并": "Undo merge",
  "撤回这次合并？": "Undo this merge?",
  "新增取舍": "Add decision",
  "新建分支": "New branch",
  "方案分支": "Scheme branches",
  "方案分支 · {0}": "Branch · {0}",
  "方案工作区": "Branch workspace",
  "方案资料包已导出": "Branch package exported",
  "方案已导入": "Branches imported",
  "方案已保存": "Branch saved",
  "方案已更新，请重新比较。": "A branch has changed. Compare again to review the new state.",
  "无此项": "Absent",
  "正在处理方案…": "Working on the branch…",
  "比较与合并": "Compare and merge",
  "比较方案": "Compare branches",
  "派生分支": "Fork branch",
  "派生基准": "Required ancestor",
  "派生自 {0} 的版本 {1}": "Forked from {0} at version {1}",
  "添加到分支": "Add to branch",
  "源方案": "Source branch",
  "父分支": "Parent branch",
  "理由": "Reason",
  "用途": "Purpose",
  "目标分支将恢复到合并前的状态。": "The target branch will return to its state before the merge.",
  "目标方案": "Target branch",
  "移除关联 {0}": "Remove link to {0}",
  "移除取舍": "Remove decision",
  "移除这条取舍？": "Remove this decision?",
  "终点": "Destination",
  "编辑取舍": "Edit decision",
  "缺失依赖": "Missing dependencies",
  "记录方案选择、理由和所依据的资料。": "Record a choice, its reason, and the evidence behind it.",
  "说明": "Description",
  "资料": "Material",
  "资料与取舍": "Materials and decisions",
  "资料仍会保留在项目中。有关联取舍时，请先编辑取舍。": "The material will stay in the project. Edit any linked decisions before removing it here.",
  "资料用途": "Material purpose",
  "起点": "Origin",
  "连线": "Connection",
  "选中方案": "Selected branch",
  "选择关联证据": "Choose evidence to link",
  "选择方案分支": "Choose a branch",
  "选择源方案": "Choose a source branch",
  "选择随方案交接的原件。未选原件仍保留关联记录。": "Choose which originals to include. Links to omitted originals stay in the branch records.",
  "选择项目资料": "Choose project material",
  "重命名分支": "Rename branch",
  "随附原件（已选 {0} 项）": "Attached originals ({0} selected)",
  "预览合并": "Preview merge",
  "高度": "Height",
  "项目方法": "Project methods",
  "方法视图": "Method views",
  "运行实例": "Runs",
  "方法模板": "Templates",
  "正在处理方法…": "Loading or saving methods…",
  "返回实例列表": "Back to runs",
  "重新读取实例": "Reload run",
  "步骤结果已保存": "Step result saved",
  "步骤已重新打开": "Step reopened",
  "从模板启动": "Start from a template",
  "刷新实例": "Refresh runs",
  "此项目还没有方法运行实例。": "This project has no method runs yet.",
  "模板版本 {0}": "Template version {0}",
  "已完成 {0} / {1} 步": "{0} of {1} steps complete",
  "加载更多实例": "Load more runs",
  "模板版本已保存": "Template version saved",
  "返回模板列表": "Back to templates",
  "读取最新版本": "Load latest version",
  "编辑模板": "Edit template",
  "归档项目无法启动运行实例。": "Archived projects cannot start runs.",
  "选择此项目要执行的步骤。": "Choose the steps to run in this project.",
  "运行实例已启动": "Run started",
  "启动所选 {0} 步": "Start with {0} selected",
  "清除步骤选择": "Clear step selection",
  "新建方法模板": "New method template",
  "刷新模板": "Refresh templates",
  "资料库还没有方法模板。": "This library has no method templates yet.",
  "加载更多模板": "Load more templates",
  "编辑模板版本 {0}": "Edit template version {0}",
  "模板名称": "Template name",
  "步骤 {0}": "Step {0}",
  "步骤名称": "Step name",
  "操作说明": "Instructions",
  "所需输入（每行一项）": "Required inputs (one per line)",
  "所需输入": "Required inputs",
  "人工检查点": "Manual checkpoint",
  "示例": "Example",
  "输出要求": "Expected output",
  "可选动作": "Optional action",
  "无动作": "None",
  "查看项目资料": "View project materials",
  "打开研究板": "Open research board",
  "上移": "Move up",
  "下移": "Move down",
  "移除步骤": "Remove step",
  "添加步骤": "Add step",
  "每个步骤最多填写 8 项所需输入。": "Enter up to 8 required inputs per step.",
  "保存新版本": "Save new version",
  "创建模板": "Create template",
  "归档项目的运行实例为只读。": "Runs in archived projects are read-only.",
  "待完成": "Pending",
  "人工检查点已确认": "Manual checkpoint confirmed",
  "步骤输出": "Step output",
  "我已确认人工检查点": "I have confirmed the manual checkpoint",
  "保存步骤结果": "Save step result",
  "编辑步骤结果": "Edit step result",
  "记录步骤结果": "Record step result",
  "重新打开这个步骤？": "Reopen this step?",
  "重新打开会清除这个步骤当前保存的输出、备注和确认。": "Reopening clears the saved output, note, and confirmation for this step.",
  "重新打开步骤": "Reopen step",
  "先选择一个目标方案，再选择源方案进行比较。": "Choose a target branch, then choose a source branch to compare.",
  "外部只读访问": "External read access",
  "开放此项目供外部读取？": "Allow external reads for this project?",
  "持有连接凭据的本机客户端可读取此项目的资料摘要、引用和目标。开放此项目会替换此前的授权。": "A local client with the credential can read this project's file summaries, references, and goal. This replaces the previous grant.",
  "开放只读连接": "Allow read access",
  "正在读取连接状态…": "Checking connection status…",
  "外部只读访问当前支持 Windows。": "External read access is available on Windows.",
  "此项目已开放只读访问。": "This project has read access enabled.",
  "当前只读授权属于另一个项目。": "Another project currently has read access.",
  "此项目尚未开放。": "This project has no active grant.",
  "授权有效至撤销、恢复备份或退出桌面程序。": "Access ends when revoked, when a backup is restored, or when the desktop app exits.",
  "重新生成凭据": "Regenerate credential",
  "撤销只读授权": "Revoke read access",
  "连接凭据": "Connection credential",
  "将凭据交给本机客户端。收起面板后可重新生成。": "Use the credential in your local client. After closing this panel, you can generate a new one.",
  "无法复制，请在凭据框中手动复制。": "Copy failed. Copy the credential directly from the field.",
  "复制凭据": "Copy credential",
  "已复制连接凭据": "Connection credential copied",
});

Object.assign(english, {
  "项目视图":"Project views",
  "图谱":"Graph",
  "资料":"Files",
  "项目图谱":"Project graph",
  "查找项目资料":"Find project files",
  "显示 {0} / {1} 份资料":"Showing {0} / {1} files",
  "资料详情":"File details",
  "引用详情":"Reference details",
  "打开原文":"Open source",
  "选择节点查看来源与用途":"Select a node to see its source and purpose",
  "在资料视图中加入项目资料":"Add project files in the Files view",
});

Object.assign(english,{"物理参数":"Physics","向心力":"Center force","排斥力":"Repulsion","连接力":"Link force","连线距离":"Link distance","继续模拟":"Resume simulation","暂停模拟":"Pause simulation"});

Object.assign(english,{"未分类":"Uncategorized","图谱分组":"Graph grouping","按标签":"By tag","按文件夹":"By folder","资料图谱":"Library graph","图谱视图":"Graph view","包含 {0} 份资料，点击节点展开或收起":"Contains {0} files. Click the node to expand or collapse."});

Object.assign(english,{"已加载 {0} / {1} 份资料":"Loaded {0} / {1} files","加载更多资料":"Load more files","更多分组":"More groups"});

Object.assign(english,{"查找资料":"Find files"});

Object.assign(english,{"布局尺度":"Layout scale","节点联动":"Node interaction","控制整体聚拢程度":"How tightly the graph gathers","控制相连节点的间距":"Spacing between connected nodes","控制节点之间的排斥":"How strongly nodes push apart","控制相连节点的牵引":"How strongly linked nodes pull together","{0}数值":"{0} value","自动模拟":"Automatic simulation"});

Object.assign(english,{"移动项目栏":"Move project panel","拖动项目栏；方向键微调，Home 复位":"Drag the project panel; use arrow keys to adjust and Home to reset","项目设置":"Project settings","图谱与项目交互":"Graph and project interaction","图谱设置":"Graph settings","显示图谱物理参数":"Show graph physics controls","在资料与项目图谱中显示参数调节面板，默认隐藏":"Show physics controls in library and project graphs. Hidden by default."});

Object.assign(english, { "单节点聚焦": "Focus one node" });

Object.assign(english, { "拖动文件节点": "Drag file node" });

Object.assign(english, { "文件连线样式": "File connection style", "曲线连线": "Curved connections", "直线连线": "Straight connections", "资料与项目图谱共用，切换不改变节点位置": "Shared by library and project graphs. Switching keeps node positions." });

Object.assign(english, { "聚焦分类时弱化其他未展开节点": "Dim other collapsed nodes when focusing a category", "收起项目栏": "Collapse project panel", "展开项目栏": "Expand project panel" });
Object.assign(english, { "展开项目栏：{0}": "Expand project panel: {0}" });

Object.assign(english,{"画面查找":"Visual search","显示画面查找":"Show visual search","在资料页显示画面查找入口":"Show the visual search entry on library pages"});

Object.assign(english, {"本机解析": "Local parsing", "按 Enter 转成胶囊": "Press Enter to apply filters", "批量操作": "Bulk actions", "起始日期": "Start date", "结束日期": "End date", "否": "No", "启用后请预览范围并建立向量索引；当前模型有可用向量后，搜索栏才会显示语义搜索开关。": "After enabling, preview the scope and build a vector index. The search bar shows the semantic switch once vectors for the current model are available."});
Object.assign(english, {"状态":"Status","采集类型":"Capture type","文件夹":"Folder"});

Object.assign(english, {
  "本机解析并应用筛选，无需模型": "Filters are interpreted and applied locally without a model.",
  "仅填写域名，不包含协议、端口或路径": "Enter only a domain, without a protocol, port, or path.",
});

Object.assign(english, {
  "对页": "Facing pages",
  "按共同标签翻阅对页": "Browse pairs with shared tags",
  "返回资料": "Back to files",
  "正在更新资料": "Updating files",
  "共同标签 · {0} 份资料": "Shared tag · {0} files",
  "翻阅对页": "Browse pairs",
  "上一组": "Previous pair",
  "下一组": "Next pair",
  "继续探索": "Explore by tag",
  "取消固定可查看其他组合": "Unpin to see other pairs",
  "← → 翻阅　Esc 返回": "← → Browse · Esc Back",
  "让两份资料，从同一枚标签相遇。": "Connect two files with a shared tag.",
  "加入至少两份资料，为它们添加相同的普通标签。": "Add at least two files and give them the same regular tag.",
  "当前已加载的资料没有共同的已确认普通标签。试试其他筛选条件。": "No confirmed regular tags are shared by the loaded files. Try other filters.",
  "取消固定": "Unpin",
  "固定此页": "Pin page",
  "已固定": "Pinned",
  "查看资料": "View file",
});

Object.assign(english, {
  "资料日历": "Library calendar",
  "跳转到有资料的月份": "Jump to a month with files",
  "日期未知": "Unknown date",
  "这一天没有资料": "No files on this day",
  "已加载的资料中没有这一天的记录": "No files on this day in the loaded results",
  "回到最近有资料的一天": "Go to the latest day with files",
  "继续查看当天资料（剩余 {0} 份）": "Show more from this day ({0} left)",
});

Object.assign(english, {
  "选填": "Optional",
  "例如，江畔建筑调研": "For example, Riverside architecture",
  "项目名称不能超过 120 个字符。": "Use up to 120 characters for the project name.",
  "记录你想解决的问题，或需要收集的资料。": "What do you want to explore or collect?",
  "项目目标超过 16 KiB，请缩短内容。": "Shorten the project goal to 16 KiB or less.",
  "项目图谱预览": "Project graph preview",
});
Object.assign(english, {
  "默认即关键词检索，按需开启": "Keyword search by default",
  "语义联想": "Semantic",
  "退出语义联想": "Exit semantic search",
  "退出自然语言": "Exit natural language",
  "语义": "Semantic",
  "自然语言": "Natural language",
  "未识别出筛选条件，请换一种描述。": "No filters recognized. Try rephrasing.",
  "请先启用语义检索并建立索引。": "Enable semantic search and build an index first.",
  "按 Enter 执行语义联想": "Press Enter to run semantic search",
  "搜索名称、标签、正文，或用自然语言筛选...": "Search names, tags, text, or filter in natural language...",
  "跳转并搜索全部资料...": "Go to and search all files...",
  "最近搜索": "Recent searches",
  "暂无搜索记录": "No recent searches",
  "自然语言筛选示例": "Natural language examples",
  "最近7天 修改的 PDF": "PDFs modified in the last 7 days",
  "需要关注，PDF": "Needs attention, PDF",
  "PDF 和 图片": "PDF and images",
  "搜索中…": "Searching…",
});
Object.assign(english, {
  "查看内容": "View content",
  "关注": "Follow",
  "识别详情": "Analysis details",
  "归属 / 项目": "Folder / project",
  "AI 建议标签": "Suggested AI tags",
  "仅本机": "Local only",
  "确认AI标签": "Accept AI tag",
  "已整理": "Organized",
  "添加标签整理": "Add a tag",
  "上一份": "Previous",
  "下一份": "Next",
});
Object.assign(english, {
 "画面主色调":"Image palette", "复制颜色{0}":"Copy color {0}", "已复制颜色{0}":"Copied color {0}",
 "案头手札":"Desk notebook", "收起手札":"Close notebook", "展开手札预览":"Expand notebook preview", "本地可用":"Available locally",
 "展开识别摘要":"Expand analysis summary", "OCR 原文":"OCR text", "物理来源":"Physical source", "关联项目":"Link project", "暂无项目，请先在左侧创建项目":"Create a project in the sidebar first",
 "AI 建议：":"AI suggestions:", "手记与备注":"Notes", "记录用途":"Record purpose", "拆解灵感":"Explore inspiration", "标记为已整理":"Mark organized", "双栏手札视图":"Two-column notebook"
});
Object.assign(english, {"下一步":"Next step"});

Object.assign(english, {"取消需要关注":"Remove attention flag"});

Object.assign(english, {"项目备注":"Project notes","项目备注超过 16 KiB，请缩短内容。":"Project notes exceed 16 KiB. Shorten the content.","记录项目背景、进展或其他备注。":"Record project context, progress or other notes.","浏览器采集":"Browser capture","来自浏览器采集的标签":"Tag associated with browser capture"});
