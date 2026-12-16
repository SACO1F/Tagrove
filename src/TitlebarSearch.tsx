import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import {
  Search,
  Sparkle,
  WandSparkles,
  ListFilter,
  X,
  FileText,
} from "lucide-react";
import {
  api,
  defaultQuery,
  message,
  type Query,
  type Results,
  type LocalFile,
} from "./api";
import type { FilterPreview } from "./Semantic";
import { filterCount } from "./FilterDetails";
import { t as ui, tf } from "./i18n";
import "./titlebar-search.css";

export type SearchPanel = "suggest" | "filters" | "fading" | null;
type Mode = "keyword" | "semantic" | "natural";
type Entry = { text: string; mode: Mode };
type Props = {
  inputRef: RefObject<HTMLInputElement | null>;
  filterRef: RefObject<HTMLButtonElement | null>;
  panel: SearchPanel;
  setPanel: (panel: SearchPanel) => void;
  query: Query;
  results: Results;
  loading: boolean;
  inFiles: boolean;
  semanticReady: boolean;
  library: string;
  onReturn: () => void;
  onPreview: (file: LocalFile) => void;
  onQuery: (query: Query) => void;
  onFilter: () => void;
  onConfigure: () => void;
};

const shortcut = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘F" : "Ctrl + F";

export function TitlebarSearch({
  inputRef,
  filterRef,
  panel,
  setPanel,
  query,
  results,
  loading,
  inFiles,
  semanticReady,
  library,
  onReturn,
  onPreview,
  onQuery,
  onFilter,
  onConfigure,
}: Props) {
  const root = useRef<HTMLDivElement>(null);
  const [text, setText] = useState(query.text);
  const [mode, setMode] = useState<Mode>("keyword");
  // Keep search history in memory and scoped to the current library.
  const [recent, setRecent] = useState<Entry[]>([]);
  const [cursor, setCursor] = useState(-1);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [preview, setPreview] = useState<Results>();
  const previewQuery = useRef<Query | null>(null);
  const [compact, setCompact] = useState(false);
  const composing = useRef(false);
  const epoch = useRef(0);
  const timer = useRef<number | undefined>(undefined);
  const ownQuery = useRef<Query | null>(null);
  const naturalBase = useRef<Query | null>(null);
  const open = panel === "suggest";
  const count = inFiles ? filterCount(query) : 0;
  const matches = inFiles ? results : preview;
  const waiting = pending || (inFiles && loading);
  const rows =
    waiting || error || !text.trim() ? [] : (matches?.files ?? []).slice(0, 5);

  function cancel() {
    window.clearTimeout(timer.current);
    epoch.current++;
  }
  useLayoutEffect(() => {
    const node = root.current!;
    const measure = () => setCompact(node.getBoundingClientRect().width < 290);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => {
      observer.disconnect();
      cancel();
    };
  }, []);
  useEffect(() => setRecent([]), [library]);
  useLayoutEffect(() => {
    if (inFiles && query === ownQuery.current) return;
    cancel();
    naturalBase.current = null;
    ownQuery.current = null;
    previewQuery.current = null;
    setText(inFiles ? query.text : "");
    setMode(inFiles && query.semanticSession ? "semantic" : "keyword");
    setPending(false);
    setPreview(undefined);
    setError("");
    setCursor(-1);
  }, [query, inFiles, library]);
  useEffect(() => {
    if (!inFiles && panel === "filters") setPanel(null);
    if (!open) {
      setCursor(-1);
      return;
    }
    function outside(e: Event) {
      if (!root.current?.contains(e.target as Node)) setPanel(null);
    }
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("focusin", outside, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("focusin", outside, true);
    };
  }, [open, setPanel, inFiles, panel]);

  function remember(value: string, kind: Mode) {
    if (!value.trim()) return;
    setRecent((items) =>
      [
        { text: value, mode: kind },
        ...items.filter((i) => i.text !== value),
      ].slice(0, 6),
    );
  }
  function focus() {
    inputRef.current?.focus();
    setPanel("suggest");
  }
  function dismiss() {
    setPanel(null);
    inputRef.current?.blur();
    setCursor(-1);
  }
  function apply(next: Query) {
    ownQuery.current = next;
    onQuery(next);
  }
  async function run(
    value: string,
    kind: Mode,
    submit: boolean,
    version: number,
  ) {
    const base = inFiles ? (naturalBase.current ?? query) : defaultQuery();
    let next: Query = {
      ...base,
      text: value,
      offset: 0,
      searchMode: "unified",
      semanticSession: "",
    };
    try {
      if (kind === "natural" && value.trim()) {
        const request = {
          text: value.trim(),
          parser: "dates",
          mode: "replace",
          timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
        };
        const plan = await api<FilterPreview>("filters.preview", request);
        if (version !== epoch.current) return;
        if (!plan.query || !plan.fingerprint) {
          setError(
            plan.warnings.join(" ") || ui("未识别出筛选条件，请换一种描述。"),
          );
          return;
        }
        const executed = await api<{ query: Query }>("search.execute", {
          preview: { ...request, anchor: plan.anchor },
          expectedFingerprint: plan.fingerprint,
          retrieval: "local",
        });
        if (version !== epoch.current) return;
        naturalBase.current = base;
        next = executed.query;
      } else if (kind === "semantic" && submit && value.trim()) {
        if (!semanticReady) {
          setError(ui("请先启用语义检索并建立索引。"));
          return;
        }
        // Only an explicit submission may send text to the configured semantic service.
        const response = await api<{ query: Query; searchWarning?: string }>(
          "search.execute",
          {
            query: { ...next, sort: "relevance" },
            retrieval: "supplement",
          },
        );
        if (version !== epoch.current) return;
        next = response.query;
        if (response.searchWarning) setError(response.searchWarning);
      }
      if (version !== epoch.current) return;
      if (kind !== "natural" || !value.trim()) naturalBase.current = null;
      if (!inFiles && !submit) {
        if (!value.trim()) {
          setPreview(undefined);
          return;
        }
        const data = await api<Results>("query", { ...next, limit: 5 });
        if (version === epoch.current) {
          previewQuery.current = next;
          setPreview(data);
        }
        return;
      }
      if (!inFiles) onReturn();
      if (
        !inFiles ||
        base !== query ||
        (kind === "natural" && value.trim()) ||
        next.semanticSession ||
        query.semanticSession ||
        query.searchMode === "semantic" ||
        next.text !== query.text
      )
        apply(next);
      if (submit) {
        remember(value, kind);
        if (kind !== "semantic" || next.semanticSession || !value.trim())
          dismiss();
      }
    } catch (e) {
      if (version === epoch.current) setError(message(e));
    } finally {
      if (version === epoch.current) setPending(false);
    }
  }
  function update(value: string, kind: Mode, submit = false) {
    cancel();
    setMode(kind);
    setText(value);
    setCursor(-1);
    setError("");
    setPending(true);
    const version = epoch.current;
    const execute = () => void run(value, kind, submit, version);
    if (submit || !value) execute();
    else timer.current = window.setTimeout(execute, 250);
  }
  function toggle(kind: Mode) {
    focus();
    update(text, mode === kind ? "keyword" : kind);
  }
  function choose(file: LocalFile) {
    cancel();
    remember(text, mode);
    if (!inFiles) {
      onReturn();
      apply(previewQuery.current ?? { ...defaultQuery(), text });
    }
    dismiss();
    onPreview(file);
  }
  const examples = [
    ui("最近7天 修改的 PDF"),
    ui("需要关注，PDF"),
    ui("PDF 和 图片"),
  ];
  return (
    <div
      ref={root}
      className="titlebar-tools"
      data-compact={compact}
      data-muted={!inFiles}
      onKeyDown={(e) => {
        if (composing.current || e.nativeEvent.isComposing || e.keyCode === 229)
          return;
        if (
          e.key === "Escape" &&
          panel === "filters" &&
          e.target === filterRef.current
        ) {
          e.stopPropagation();
          setPanel(null);
        } else if (
          e.key === "Escape" &&
          (open || e.target === inputRef.current)
        ) {
          e.preventDefault();
          e.stopPropagation();
          if (text) {
            update("", mode);
            focus();
          } else dismiss();
        }
      }}
    >
      <div
        className="titlebar-search"
        id="workspace-search"
        onClick={(e) => {
          if (!(e.target as Element).closest("button,input")) focus();
        }}
      >
        {mode === "keyword" ? (
          <Search size={15} />
        ) : (
          <Sparkle className="ai-mark" size={14} />
        )}
        {mode !== "keyword" && (
          <button
            className="mode-chip"
            onClick={() => toggle(mode)}
            aria-label={
              mode === "semantic" ? ui("退出语义联想") : ui("退出自然语言")
            }
          >
            <span>{mode === "semantic" ? ui("语义") : ui("自然语言")}</span>
            <X size={11} />
          </button>
        )}
        <input
          ref={inputRef}
          type="text"
          value={text}
          maxLength={256}
          autoComplete="off"
          aria-label={ui("搜索文件")}
          aria-keyshortcuts="Control+F Meta+F"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={open}
          aria-controls={open ? "search-options" : undefined}
          aria-activedescendant={
            open && rows[cursor] ? "quick-result-" + cursor : undefined
          }
          placeholder={
            inFiles
              ? ui("搜索名称、标签、正文，或用自然语言筛选...")
              : ui("跳转并搜索全部资料...")
          }
          onFocus={() => setPanel("suggest")}
          onClick={() => setPanel("suggest")}
          onCompositionStart={() => {
            composing.current = true;
            cancel();
            setCursor(-1);
          }}
          onCompositionEnd={(e) => {
            composing.current = false;
            update(e.currentTarget.value, mode);
          }}
          onChange={(e) => {
            if (composing.current || (e.nativeEvent as InputEvent).isComposing)
              setText(e.target.value);
            else update(e.target.value, mode);
          }}
          onKeyDown={(e) => {
            if (
              composing.current ||
              e.nativeEvent.isComposing ||
              e.keyCode === 229
            )
              return;
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              setPanel("suggest");
              if (rows.length)
                setCursor((i) =>
                  e.key === "ArrowDown"
                    ? (i + 1) % rows.length
                    : i <= 0
                      ? rows.length - 1
                      : i - 1,
                );
            } else if (e.key === "Enter") {
              e.preventDefault();
              if (open && rows[cursor]) choose(rows[cursor]);
              else update(text, mode, true);
            }
          }}
        />
        {!text && !compact && <kbd>{shortcut}</kbd>}
        {text && (
          <button
            className="search-clear"
            aria-label={ui("清空搜索")}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => {
              update("", mode);
              focus();
            }}
          >
            <X size={14} />
          </button>
        )}
        <span className="search-divider" />
        <button
          ref={filterRef}
          type="button"
          className={"filter-button" + (count ? " engaged" : "")}
          aria-label={ui("筛选")}
          aria-expanded={panel === "filters"}
          aria-controls={panel === "filters" ? "workspace-filters" : undefined}
          onClick={(e) => {
            e.stopPropagation();
            if (!inFiles) {
              cancel();
              onReturn();
              apply(defaultQuery());
            }
            onFilter();
          }}
        >
          <ListFilter size={13} />
          {!compact && ui("筛选")}
          {count > 0 && <span>{count}</span>}
        </button>
      </div>
      {open && (
        <section
          className="search-suggestions"
          onMouseDown={(e) => e.preventDefault()}
        >
          <div className="search-modes">
            <span>{ui("默认即关键词检索，按需开启")}</span>
            <button
              aria-pressed={mode === "semantic"}
              onClick={() => toggle("semantic")}
            >
              <Sparkle size={13} />
              {ui("语义联想")}
            </button>
            <button
              aria-pressed={mode === "natural"}
              onClick={() => toggle("natural")}
            >
              <WandSparkles size={13} />
              {ui("自然语言")}
            </button>
          </div>
          {mode === "semantic" && !semanticReady && (
            <button
              className="search-configure"
              onClick={() => {
                dismiss();
                onConfigure();
              }}
            >
              {ui("请先启用语义检索并建立索引。")}
            </button>
          )}
          {mode === "semantic" && semanticReady && (
            <p>{ui("按 Enter 执行语义联想")}</p>
          )}
          {!text.trim() && (
            <>
              <p>{ui("最近搜索")}</p>
              <div className="search-recent">
                {!recent.length && <span>{ui("暂无搜索记录")}</span>}
                {recent.map((item) => (
                  <button
                    key={item.text}
                    title={item.text}
                    onClick={() => {
                      focus();
                      update(item.text, item.mode);
                    }}
                  >
                    {item.text}
                  </button>
                ))}
              </div>
              <p>{ui("自然语言筛选示例")}</p>
              {examples.map((example) => (
                <button
                  key={example}
                  className="suggestion-row"
                  onClick={() => update(example, "natural", true)}
                >
                  <WandSparkles size={14} />
                  {example}
                </button>
              ))}
            </>
          )}
          {text.trim() &&
            inFiles &&
            results.localSearch?.contentEnabled === false && (
              <p>{ui("正文索引未开启，仅搜索文件信息")}</p>
            )}
          {text.trim() && (
            <p role="status">
              {error ||
                (waiting
                  ? ui("搜索中…")
                  : tf("共 {0} 份资料符合当前条件", matches?.total ?? 0))}
            </p>
          )}
          <div id="search-options" role="listbox" aria-label={ui("文件结果")}>
            {rows.map((file, index) => (
              <button
                role="option"
                className="suggestion-row"
                aria-selected={cursor === index}
                id={"quick-result-" + index}
                key={file.id}
                onClick={() => choose(file)}
                title={file.path}
              >
                <FileText size={15} />
                <span>{file.name}</span>
              </button>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
