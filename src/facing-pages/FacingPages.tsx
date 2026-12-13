import { useEffect, type ReactNode, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowUpRight,
  BookOpen,
  ChevronLeft,
  ChevronRight,
  Pin,
  PinOff,
  Tag,
} from "lucide-react";
import { date, kindNames, statusNames } from "../api";
import { t, tf } from "../i18n";
import { FileGlyph } from "../FileGlyph";
import {
  indexTopics,
  makeSpreads,
  type PageItem,
  type Pin as PagePin,
} from "./pairing";
import "./facing-pages.css";
import { GlideSelect } from "../GlideSelect";

type Props = {
  items: readonly PageItem[];
  total: number;
  loading: boolean;
  selected: readonly string[];
  included: readonly string[];
  renderPreview: (id: string) => ReactNode;
  onPreview: (id: string) => void;
  onBack: () => void;
};
type Cursor = {
  topic?: string;
  focus?: string;
  pin?: PagePin;
  left?: string;
  right?: string;
};

export function FacingPages({
  items,
  total,
  loading,
  selected,
  included,
  renderPreview,
  onPreview,
  onBack,
}: Props) {
  const home = useRef<HTMLButtonElement>(null);
  const surface = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    home.current?.focus({ preventScroll: true });
  }, []);
  const groups = useMemo(() => indexTopics(items), [items]);
  const [cursor, setCursor] = useState<Cursor>(() => ({
    focus: selected[0],
    left: selected[0],
    right: selected[1],
  }));
  const pin = cursor.pin;
  const [visited, setVisited] = useState<string[]>([]);
  const spreads = useMemo(() => {
    const focus = pin?.id ?? cursor.focus;
    const related =
      items.find((item) => item.id === focus)?.tags.map((tag) => tag.id) ?? [];
    const topics = [
      ...(cursor.topic ? [cursor.topic] : []),
      ...included.filter((id) => related.includes(id)),
      ...related,
      ...included,
    ];
    return makeSpreads(groups, topics, focus, pin);
  }, [groups, items, included, cursor.topic, cursor.focus, pin]);
  // A background refresh may remove the pinned file, or its last shared topic.
  useLayoutEffect(() => {
    if (pin && !spreads.length) setCursor({});
  }, [pin, spreads.length]);
  const index = Math.max(
    0,
    spreads.findIndex(
      (p) =>
        (p.left.id === cursor.left && p.right.id === cursor.right) ||
        (p.right.id === cursor.left && p.left.id === cursor.right),
    ),
  );
  const pair = spreads[index];
  useLayoutEffect(() => {
    if (!pair) return;
    setVisited(old => [...new Set([...old, pair.left.id, pair.right.id])]);
  }, [pair?.left.id, pair?.right.id]);
  const deck = [...new Set([...visited, ...(pair ? [pair.left.id, pair.right.id] : [])])];

  const move = (offset: number) => {
    if (spreads.length < 2) return;
    const next = spreads[(index + offset + spreads.length) % spreads.length];
    setCursor({ ...cursor, left: next.left.id, right: next.right.id });
    surface.current?.scrollTo({ top: 0 });
  };
  function follow(topic: string) {
    const focus =
      pin?.id ??
      [pair.left, pair.right].find((item) =>
        item.tags.some((tag) => tag.id === topic),
      )?.id;
    setCursor({ topic, focus, pin });
    surface.current?.scrollTo({ top: 0 });
  }
  useEffect(() => {
    const keyboard = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      if (e.isComposing || e.altKey || e.ctrlKey || e.metaKey ||
          target.closest('[role="dialog"], input, textarea, [contenteditable="true"], [role="listbox"]') ||
          target.closest('[role="combobox"][aria-expanded="true"]')) return;
      if (!["Escape", "ArrowRight", "ArrowLeft"].includes(e.key)) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") onBack();
      else move(e.key === "ArrowLeft" ? -1 : 1);
    };
    document.addEventListener("keydown", keyboard);
    return () => document.removeEventListener("keydown", keyboard);
  });
  return (
    <section
      className="facing-pages"
      aria-label={t("对页")}

    >
      <header className="fp-bar">
        <button ref={home} onClick={onBack}>
          <ArrowLeft size={16} />
          {t("返回资料")}
        </button>
        <span className="fp-masthead">
          <BookOpen size={18} />
          {t("对页")}
        </span>
        <span className="fp-range" role="status">
          {loading
            ? t("正在更新资料")
            : tf("已加载 {0} / {1} 份资料", items.length, total)}
        </span>
      </header>
      {pair ? (
        <>
          <div ref={surface} className="fp-surface">
            <div className="fp-heading">
              <div className="fp-topic">
                <span>
                  <Tag size={14} />
                  {tf("共同标签 · {0} 份资料", pair.count)}
                </span>
                <h1>{pair.topic.name}</h1>
              </div>
              <nav aria-label={t("翻阅对页")}>
                <button
                  onClick={() => move(-1)}
                  aria-label={t("上一组")}
                  disabled={spreads.length < 2}
                >
                  <ChevronLeft size={19} />
                </button>
                <span aria-live="polite" aria-atomic="true">
                  {String(index + 1).padStart(2, "0")} /{" "}
                  {String(spreads.length).padStart(2, "0")}
                </span>
                <button
                  onClick={() => move(1)}
                  aria-label={t("下一组")}
                  disabled={spreads.length < 2}
                >
                  <ChevronRight size={19} />
                </button>
              </nav>
            </div>
            <div className="fp-spread">
              {deck.map(id => {
                const item = items.find(item => item.id === id);
                if (!item) return null;
                const side = pair.left.id === id ? "left" : pair.right.id === id ? "right" : undefined;
                const fixed = pin?.id === item.id;
                const toggle = () =>
                  setCursor({
                    topic: pair.topic.id,
                    focus: fixed ? pair.left.id : item.id,
                    left: pair.left.id,
                    right: pair.right.id,
                    pin: fixed ? undefined : { id: item.id, side: side ?? "left" },
                  });
                return (
                  <FacingPageItem
                    key={item.id}
                    side={side}
                    item={item}
                    fixed={fixed}
                    onPin={toggle}
                    topic={pair.topic.id}
                    preview={renderPreview(item.id)}
                    onOpen={() => onPreview(item.id)}
                    follow={(id) =>
                      setCursor({
                        topic: id,
                        focus: item.id,
                        pin: fixed ? pin : undefined,
                      })
                    }
                    canFollow={(id) => groups.has(id) && (!pin || fixed)}
                  />
                );
              })}
            </div>
          </div>
          <footer className="fp-footer">
            <div className="fp-picker">
              <span>{t("继续探索")}</span>
              <GlideSelect
                ariaLabel={t("继续探索")}
                value={pair.topic.id}
                onChange={follow}
                options={Array.from(groups.values())
                  .filter(g => !pin || g.items.some(i => i.id === pin.id))
                  .map(g => ({value:g.topic.id,label:g.topic.name}))}
              />
            </div>
            <span>
              {pin && spreads.length === 1
                ? t("取消固定可查看其他组合")
                : t("← → 翻阅　Esc 返回")}
            </span>
          </footer>
        </>
      ) : (
        <div className="fp-empty" role="status">
          <BookOpen size={50} strokeWidth={1.15} />
          <h2>
            {loading ? t("正在更新资料") : t("让两份资料，从同一枚标签相遇。")}
          </h2>
          {!loading && (
            <p>
              {items.length < 2
                ? t("加入至少两份资料，为它们添加相同的普通标签。")
                : t(
                    "当前已加载的资料没有共同的已确认普通标签。试试其他筛选条件。",
                  )}
            </p>
          )}
          <button onClick={onBack}>{t("返回资料")}</button>
        </div>
      )}
    </section>
  );
}

function FacingPageItem({
  item,
  side,
  preview,
  fixed,
  topic,
  onPin,
  onOpen,
  follow,
  canFollow,
}: {
  item: PageItem;
  side?: "left" | "right";
  preview?: ReactNode;
  fixed: boolean;
  topic: string;
  onPin: () => void;
  onOpen: () => void;
  follow: (id: string) => void;
  canFollow: (id: string) => boolean;
}) {
  const available = item.status === "available";
  const pinLabel = fixed ? t("取消固定") : t("固定此页");
  return (
    <article className="fp-page" data-fixed={fixed} hidden={!side} style={{order:side === "left" ? 0 : 1}}>
      <div className="fp-art" key={item.id}>
        {available && preview ? (
          preview
        ) : (
          <div className="fp-paper">
            <FileGlyph extension={item.extension} />
            <span>
              {kindNames[item.kind] || item.extension}　{date(item.added)}
            </span>
            <strong>{item.name}</strong>
            {available && item.excerpt && <p>{item.excerpt}</p>}
            {!available && <p>{statusNames[item.status] || item.status}</p>}
          </div>
        )}
      </div>
      <div className="fp-caption">
        <h2>{item.name}</h2>
        <button
          aria-pressed={fixed}
          onClick={onPin}
          aria-label={pinLabel}
          data-tooltip={pinLabel}
        >
          {fixed ? <PinOff size={15} /> : <Pin size={15} />}
          <span>{fixed ? t("已固定") : pinLabel}</span>
        </button>
        <button
          onClick={onOpen}
          disabled={!available}
          aria-label={t("查看资料")}
          data-tooltip={t("查看资料")}
        >
          <ArrowUpRight size={17} />
          <span>{t("查看资料")}</span>
        </button>
      </div>
      <div className="fp-related">
        {item.tags.map((tag) =>
          tag.id === topic || !canFollow(tag.id) ? (
            <span key={tag.id} data-common={tag.id === topic}>
              {tag.name}
            </span>
          ) : (
            <button key={tag.id} onClick={() => follow(tag.id)}>
              {tag.name}
              <ArrowUpRight size={12} />
            </button>
          ),
        )}
      </div>
    </article>
  );
}
