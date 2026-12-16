import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import {
  ChevronDown,
  FolderOpen,
  RefreshCw,
  Search,
  Sparkles,
  X,
} from "lucide-react";
import { kindNames, tagSearch, type Query, type Tag } from "./api";
import { dateBoundary, localDateValue } from "./calendar";
import { DateFilter } from "./DateFilter";
import { GlideSelect } from "./GlideSelect";
import { t as ui, tf } from "./i18n";

const defaults = {
  kinds: [],
  searchScope: "all",
  status: "",
  captureKind: "",
  sourceHost: "",
  directory: "",
  recursive: true,
  dateBasis: undefined,
  dateTimezone: undefined,
  from: undefined,
  to: undefined,
  mode: "all",
  include: [],
  exclude: [],
} satisfies Partial<Query>;

export function filterCount(q: Query) {
  return q.kinds.length + q.include.length + q.exclude.length + [
    q.searchScope && q.searchScope !== "all", q.status, q.captureKind,
    q.sourceHost?.trim(), q.directory, q.mode !== defaults.mode,
    q.dateBasis === "added" || q.dateBasis === "viewed" || q.from != null || q.to != null,
  ].filter(Boolean).length;
}

export function hasFilterConditions(q: Query) {
  return filterCount(q) > 0;
}

function FilterRow({
  label,
  children,
  className = "",
}: {
  label: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={`filter-row ${className}`}>
      <span className="filter-label">{label}</span>
      <div className="filter-control">{children}</div>
    </div>
  );
}

export function FilterDetails({
  query,
  tags,
  total,
  loading,
  onChange: patch,
  savedFilters,
  chooseDirectory,
  naturalText,
  onNaturalText,
  onNatural,
}: {
  query: Query;
  tags: Tag[];
  total: number;
  loading: boolean;
  onChange: (patch: Partial<Query>) => void;
  savedFilters: ReactNode;
  chooseDirectory: (onPick: (path: string) => void) => void;
  naturalText: string;
  onNaturalText: (text: string) => void;
  onNatural: () => void;
}) {
  const [tagText, setTagText] = useState("");
  const [expanded, setExpanded] = useState(true);
  const [customDays, setCustomDays] = useState("");
  const [dateRevision, setDateRevision] = useState(0);
  const [invalidHost, setInvalidHost] = useState<string>();
  const listId = useId();
  const tagBox = useRef<HTMLDivElement>(null);
  const customApplied = useRef<ReturnType<typeof recentRange>>(undefined);
  const current = query;
  useEffect(() => setInvalidHost(undefined), [current.sourceHost]);
  useEffect(() => {
    const range = customApplied.current;
    if (range && (range.from !== current.from || range.to !== current.to)) {
      customApplied.current = undefined;
      setCustomDays("");
    }
  }, [current.from, current.to]);

  const changeHost = (value: string) => {
    const host = value.trim();
    if (host) {
      try {
        const url = new URL(`https://${host}/`);
        if (
          !url.hostname ||
          host.length > 253 ||
          /[\s/?#@*\\]/.test(host) ||
          (host.includes(":") && !/^\[[^\]]+\]$/.test(host))
        ) {
          setInvalidHost(value);
          return;
        }
      } catch {
        setInvalidHost(value);
        return;
      }
    }
    setInvalidHost(undefined);
    patch({ sourceHost: value });
  };

  const toggleTag = (id: string, field: "include" | "exclude") => {
    const other = field === "include" ? "exclude" : "include";
    const values = current[field];
    patch({
      [field]: values.includes(id)
        ? values.filter((tag) => tag !== id)
        : [...values, id],
      [other]: current[other].filter((tag) => tag !== id),
    });
  };
  const timezone = () =>
    Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  const recentRange = (days: number) => {
    if (!Number.isSafeInteger(days) || days < 1) return;
    const end = new Date();
    const start = new Date(end);
    start.setDate(start.getDate() - days + 1);
    const from = dateBoundary(localDateValue(start));
    if (from === undefined) return;
    return {
      from,
      to: dateBoundary(localDateValue(end), true),
      dateTimezone: timezone(),
    };
  };
  const daysRange = (value: string) =>
    /^\d+$/.test(value.trim()) ? recentRange(Number(value)) : undefined;
  const customRange = daysRange(customDays);
  const customDayInvalid = !!customDays.trim() && !customRange;
  const applyRecentRange = (
    range: NonNullable<ReturnType<typeof recentRange>>,
  ) => {
    patch(range);
    setDateRevision((revision) => revision + 1);
  };
  const recent = (days: number) => {
    setCustomDays("");
    customApplied.current = undefined;
    const range = recentRange(days);
    if (range) applyRecentRange(range);
  };
  const selectedCount = current.include.length + current.exclude.length;
  const matchingTags = tags.filter((tag) => tagSearch(tag, tagText));
  const tagHint = ui("左击包含 · 点 − 排除");
  const hasCurrentConditions = hasFilterConditions(current);
  const dateLabels =
    current.dateBasis === "added"
      ? [ui("加入起始日期"), ui("加入结束日期")]
      : current.dateBasis === "viewed"
        ? [ui("查看起始日期"), ui("查看结束日期")]
        : [ui("修改起始日期"), ui("修改结束日期")];

  return (
    <section className="filter-panel" aria-label={ui("文件筛选")}>
      <header className="filter-intelligence">
        <div className="natural-filter-entry">
          <label className="filter-search-field">
            <Sparkles size={16} aria-hidden="true" />
            <input
              aria-label={ui("用一句话设置条件")}
              placeholder={ui("描述筛选条件")}
              value={naturalText}
              onChange={(event) => onNaturalText(event.target.value)}
              onKeyDown={(event) => {
                if (
                  event.key === "Enter" &&
                  !event.nativeEvent.isComposing &&
                  naturalText.trim()
                ) {
                  event.preventDefault();
                  onNatural();
                }
              }}
            />
          </label>
          <button
            type="button"
            className="button"
            disabled={!naturalText.trim()}
            onClick={onNatural}
          >
            {ui("自然语言筛选")}
          </button>
        </div>
        <p>{ui("本机解析并应用筛选，无需模型")}</p>
      </header>

      <div className="filter-conditions">
        {savedFilters}
        <FilterRow label={ui("文件类型")}>
          <div
            className="filter-choices"
            role="group"
            aria-label={ui("文件类型")}
          >
            <button
              type="button"
              aria-pressed={!current.kinds.length}
              onClick={() => patch({ kinds: [] })}
            >
              {ui("全部")}
            </button>
            {["image", "pdf", "text", "office", "web", "other"].map((id) => (
              <button
                type="button"
                key={id}
                aria-pressed={current.kinds.includes(id)}
                onClick={() =>
                  patch({
                    kinds: current.kinds.includes(id)
                      ? current.kinds.filter((kind) => kind !== id)
                      : [...current.kinds, id],
                  })
                }
              >
                {kindNames[id]}
              </button>
            ))}
          </div>
        </FilterRow>

        <FilterRow label={ui("搜索范围")}>
          <GlideSelect
            ariaLabel={ui("搜索范围")}
            value={current.searchScope || "all"}
            onChange={(value) =>
              patch({ searchScope: value as Query["searchScope"] })
            }
            options={[
              { value: "all", label: ui("名称、标签、备注与正文") },
              { value: "name", label: ui("仅文件名") },
              { value: "body", label: ui("仅正文") },
            ]}
          />
        </FilterRow>
        <FilterRow label={ui("文件状态")}>
          <GlideSelect
            ariaLabel={ui("文件状态筛选")}
            value={current.status}
            onChange={(status) => patch({ status })}
            options={[
              { value: "", label: ui("全部状态") },
              { value: "available", label: ui("可用") },
              { value: "missing", label: ui("文件缺失") },
              { value: "offline", label: ui("存储离线") },
              { value: "inaccessible", label: ui("访问异常") },
            ]}
          />
        </FilterRow>
        <FilterRow label={ui("采集来源")}>
          <div className="filter-source">
            <GlideSelect
              ariaLabel={ui("采集类型")}
              value={current.captureKind || ""}
              onChange={(captureKind) => patch({ captureKind })}
              options={[
                { value: "", label: ui("全部采集类型") },
                { value: "web_page", label: ui("网页链接") },
                { value: "web_excerpt", label: ui("文字摘录") },
                { value: "web_image", label: ui("网页图片") },
              ]}
            />
            <input
              aria-label={ui("来源网站域名")}
              placeholder="example.com"
              aria-invalid={invalidHost !== undefined || undefined}
              data-tooltip={
                invalidHost !== undefined
                  ? ui("仅填写域名，不包含协议、端口或路径")
                  : undefined
              }
              value={invalidHost ?? current.sourceHost ?? ""}
              onChange={(event) => changeHost(event.target.value)}
            />
          </div>
        </FilterRow>
        <FilterRow label={ui("文件夹")}>
          <div className="filter-folder">
            <button
              type="button"
              className="button directory-filter"
              onClick={() =>
                chooseDirectory((directory) => patch({ directory }))
              }
              data-tooltip={current.directory || undefined}
            >
              <FolderOpen size={14} />
              <span>
                {current.directory.split(/[\\/]/).filter(Boolean).at(-1) ||
                  ui("限定文件夹")}
              </span>
              <ChevronDown size={14} />
            </button>
            {current.directory && (
              <div className="filter-folder-options">
                <label>
                  <input
                    type="checkbox"
                    checked={current.recursive}
                    aria-label={ui("包含子目录")}
                    data-tooltip={ui("包含子目录")}
                    onChange={(event) =>
                      patch({ recursive: event.target.checked })
                    }
                  />
                  <span>{ui("包含子目录")}</span>
                </label>
                <button
                  type="button"
                  className="icon-button"
                  aria-label={ui("清除目录筛选")}
                  onClick={() => patch({ directory: "", recursive: true })}
                >
                  <X size={14} />
                </button>
              </div>
            )}
          </div>
        </FilterRow>

        <FilterRow className="filter-time-row" label={ui("时间范围")}>
          <div className="filter-dates time-range-controls">
            <div className="time-range-main">
            <GlideSelect
              ariaLabel={ui("日期依据")}
              value={current.dateBasis || "modified"}
              onChange={(basis) =>
                patch({
                  dateBasis:
                    basis === "modified"
                      ? undefined
                      : (basis as Query["dateBasis"]),
                })
              }
              options={[
                { value: "modified", label: ui("修改时间") },
                { value: "added", label: ui("加入时间") },
                { value: "viewed", label: ui("查看时间") },
              ]}
            />
            <div className="filter-date-fields date-range-group" key={dateRevision}>
              <DateFilter
                aria-label={dateLabels[0]}
                value={
                  current.from == null
                    ? ""
                    : localDateValue(new Date(current.from))
                }
                onChange={(value) => {
                  setCustomDays("");
                  customApplied.current = undefined;
                  patch({
                    from: value ? dateBoundary(value) : undefined,
                    dateTimezone: timezone(),
                  });
                }}
              />
              <span>{ui("至")}</span>
              <DateFilter
                aria-label={dateLabels[1]}
                value={
                  current.to == null
                    ? ""
                    : localDateValue(new Date(current.to - 1))
                }
                onChange={(value) => {
                  setCustomDays("");
                  customApplied.current = undefined;
                  patch({
                    to: value ? dateBoundary(value, true) : undefined,
                    dateTimezone: timezone(),
                  });
                }}
              />
            </div>
            </div>
            <div className="filter-date-shortcuts quick-days-group">
              <button
                aria-label={ui("近7天")}
                type="button"
                onClick={() => {
                  recent(7);
                }}
              >
                <span>{ui("近7天")}</span>
                <span className="filter-days-short" aria-hidden="true">7d</span>
              </button>
              <button
                aria-label={ui("近30天")}
                type="button"
                onClick={() => {
                  recent(30);
                }}
              >
                <span>{ui("近30天")}</span>
                <span className="filter-days-short" aria-hidden="true">30d</span>
              </button>
              <label className="filter-date-custom">
                <span>{ui("近")}</span>
                <input
                  type="text"
                  inputMode="numeric"
                  autoComplete="off"
                  aria-label={ui("自定义最近天数")}
                  aria-invalid={customDayInvalid || undefined}
                  data-tooltip={ui("请输入有效的正整数天数")}
                  value={customDays}
                  onChange={(event) => {
                    const value = event.target.value;
                    setCustomDays(value);
                    const range = daysRange(value);
                    if (range) {
                      customApplied.current = range;
                      applyRecentRange(range);
                    } else if (!value.trim() && customApplied.current) {
                      customApplied.current = undefined;
                      patch({
                        from: undefined,
                        to: undefined,
                        dateTimezone: undefined,
                      });
                      setDateRevision((revision) => revision + 1);
                    }
                  }}
                />
                <span>{ui("天")}</span>
              </label>
            </div>
          </div>
        </FilterRow>

        <div className="filter-tags">
          <FilterRow label={ui("标签条件")}>
            <div className="filter-tag-controls">
              <GlideSelect
                ariaLabel={ui("标签匹配方式")}
                value={current.mode}
                onChange={(mode) => patch({ mode })}
                options={[
                  { value: "all", label: ui("全部标签") },
                  { value: "any", label: ui("任一标签") },
                ]}
              />
              <label className="filter-search-field">
                <Search size={14} aria-hidden="true" />
                <input
                  aria-label={ui("查找筛选标签")}
                  placeholder={ui("查找标签")}
                  value={tagText}
                  onChange={(event) => {
                    setTagText(event.target.value);
                    if (tagBox.current) tagBox.current.scrollTop = 0;
                  }}
                />
              </label>
            </div>
          </FilterRow>
          <div
            id={listId}
            className={`filter-tag-list ${expanded ? "is-expanded" : ""}`}
          >
            <div className="filter-tag-scroll" ref={tagBox}>
              {!matchingTags.length && (
                <span className="filter-tag-empty">{ui("没有匹配的标签")}</span>
              )}
              {matchingTags.map((tag) => {
                const included = current.include.includes(tag.id);
                const excluded = current.exclude.includes(tag.id);
                return (
                  <span
                    key={tag.id}
                    className={`tag-chip ${included ? "included" : ""} ${excluded ? "excluded" : ""}`}
                    title={tag.name}
                  >
                    <button
                      type="button"
                      className="tag-main"
                      aria-label={tag.name}
                      aria-pressed={included}
                      onClick={() => toggleTag(tag.id, "include")}
                    >
                      {included && (
                        <span className="tag-plus" aria-hidden="true">+</span>
                      )}
                      <span className="tag-main-label">{tag.name}</span>
                    </button>
                    <button
                      type="button"
                      className="tag-exclude"
                      aria-pressed={excluded}
                      aria-label={tf("排除{0}", tag.name)}
                      onClick={() => toggleTag(tag.id, "exclude")}
                    >
                      <span aria-hidden="true" />
                    </button>
                  </span>
                );
              })}
            </div>
          </div>
          <div className="filter-tag-summary">
            <span aria-live="polite">
              {selectedCount
                ? tf(
                    "包含 {0} · 排除 {1}",
                    current.include.length,
                    current.exclude.length,
                  )
                : tf("已选 {0} 个", 0)}
            </span>
            <div className="filter-tag-tools">
              <span className="filter-tag-hint" title={tagHint}>
                {tagHint}
              </span>
              <button
                type="button"
                className="filter-tag-toggle"
                aria-expanded={expanded}
                aria-controls={listId}
                onClick={() => {
                  if (expanded && tagBox.current) tagBox.current.scrollTop = 0;
                  setExpanded((value) => !value);
                }}
              >
                {ui(expanded ? "收起" : "展开")}
                <ChevronDown size={12} />
              </button>
              {selectedCount > 0 && (
                <button
                  type="button"
                  onClick={() => patch({ include: [], exclude: [] })}
                >
                  {ui("清空")}
                </button>
              )}
            </div>
          </div>
        </div>
      </div>

      <footer className="filter-footer">
        <button
          type="button"
          className="filter-reset"
          disabled={!hasCurrentConditions && invalidHost === undefined && !customDays}
          onClick={() => {
            patch(defaults);
            setTagText("");
            setCustomDays("");
            customApplied.current = undefined;
            setInvalidHost(undefined);
            setDateRevision((revision) => revision + 1);
          }}
        >
          <RefreshCw size={14} />
          {ui("重置筛选")}
        </button>
        <span className="filter-result-count" role="status">
          {loading
            ? ui("正在统计匹配资料…")
            : tf("共 {0} 份资料符合当前条件", total)}
        </span>
      </footer>
    </section>
  );
}
export function ActiveFilters({ query: q, tags, onOpen }: {
  query: Query;
  tags: Tag[];
  onOpen: () => void;
}) {
  const names = new Map(tags.map(tag => [tag.id, tag.name]));
  const labels: Record<string, string> = {
    available: ui("可用"), missing: ui("文件缺失"), offline: ui("存储离线"),
    inaccessible: ui("访问异常"), web_page: ui("网页链接"),
    web_excerpt: ui("文字摘录"), web_image: ui("网页图片"),
  };
  const conditions = [
    ...q.kinds.map(id => kindNames[id] ?? id),
    q.searchScope === "name" && ui("仅文件名"),
    q.searchScope === "body" && ui("仅正文"),
    q.status && (labels[q.status] ?? q.status),
    q.captureKind && (labels[q.captureKind] ?? q.captureKind),
    q.sourceHost, q.directory,
    q.dateBasis === "added" ? ui("加入时间") : q.dateBasis === "viewed"
      ? ui("查看时间") : (q.from != null || q.to != null) && ui("修改时间"),
    (q.from != null || q.to != null) &&
      [q.from == null ? "…" : localDateValue(new Date(q.from)),
       q.to == null ? "…" : localDateValue(new Date(q.to - 1))].join(" – "),
    q.mode === "any" && ui("任一标签"),
    ...q.include.map(id => names.get(id) ?? id),
    ...q.exclude.map(id => tf("排除{0}", names.get(id) ?? id)),
  ].filter(Boolean).join("  ·  ");
  return (
    <button className="active-filter-summary" onClick={onOpen} title={conditions}>
      {conditions}
    </button>
  );
}
