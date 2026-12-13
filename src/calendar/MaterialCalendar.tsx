import { useMemo, useState, useEffect, useRef } from "react";
import {
  ChevronLeft,
  ChevronRight,
  ChevronDown,
  CalendarDays,
  LoaderCircle,
} from "lucide-react";
import type { LocalFile } from "../api";
import { t as ui, tf, useLanguage } from "../i18n";
import { Preview } from "../preview";
import {
  dayKey,
  indexDays,
  monthCells,
  monthOf,
  type CalendarCursor,
} from "./dates";
import "./calendar.css";
import { RubberSegment } from "../ReaderControls";

type Props = {
  files: LocalFile[];
  total: number;
  selected: string[];
  cursor: CalendarCursor;
  onChange: (cursor: CalendarCursor) => void;
  onSelect: (
    file: LocalFile,
    event: React.MouseEvent,
    range: LocalFile[],
  ) => void;
  onOpen: (file: LocalFile) => void;
  loading: boolean;
  hasMore: boolean;
  onMore: () => void;
};

const visual = (file: LocalFile) =>
  file.kind === "image" || file.kind === "pdf";
function Print({ file }: { file: LocalFile }) {
  return visual(file) && file.status === "available" ? (
    <Preview file={file} compact />
  ) : (
    <span className="calendar-paper">
      {(file.extension || file.kind).toUpperCase().slice(0, 5)}
    </span>
  );
}

function ContactSheet({
  items,
  selected,
  onSelect,
  onOpen,
}: Pick<Props, "selected" | "onSelect" | "onOpen"> & { items: LocalFile[] }) {
  const [limit, setLimit] = useState(36);
  const marked = new Set(selected);
  return (
    <>
      <div className="calendar-sheet">
        {items.slice(0, limit).map((file) => (
          <button
            key={file.id}
            type="button"
            data-file-id={file.id}
            className={`file-card calendar-file ${marked.has(file.id) ? "is-selected" : ""}`}
            aria-label={file.name}
            aria-pressed={marked.has(file.id)}
            onClick={(event) => onSelect(file, event, items)}
            onDoubleClick={() => onOpen(file)}
          >
            <span className="calendar-art" aria-hidden="true">
              <Print file={file} />
              {!visual(file) && (
                <strong>{file.name.replace(/\.[^.]+$/, "")}</strong>
              )}
            </span>
            <span className="calendar-caption" data-tooltip={file.path}>
              {file.name}
            </span>
          </button>
        ))}
      </div>
      {items.length > limit && (
        <button
          className="button quiet calendar-more"
          onClick={() => setLimit((n) => n + 36)}
        >
          {tf("继续查看当天资料（剩余 {0} 份）", items.length - limit)}
        </button>
      )}
    </>
  );
}

export function MaterialCalendar({
  files,
  total,
  selected,
  cursor,
  onChange,
  onSelect,
  onOpen,
  loading,
  hasMore,
  onMore,
}: Props) {
  const lang = useLanguage();
  const { basis } = cursor;
  const { days, months, latest } = useMemo(
    () => indexDays(files, basis),
    [files, basis],
  );
  const [today, setToday] = useState(() => dayKey(Date.now()));
  useEffect(() => {
    const check = () => setToday(dayKey(Date.now()));
    const timer = window.setInterval(check, 60000);
    window.addEventListener("focus", check);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", check);
    };
  }, []);
  const active = cursor.day ?? (latest || (days.has(0) ? 0 : today));
  const month = monthOf(active || latest || today);
  const cells = monthCells(month);
  const items = days.get(active) ?? [];
  const labels = useMemo(
    () => ({
      full: new Intl.DateTimeFormat(lang, { dateStyle: "full" }),
      short: new Intl.DateTimeFormat(lang, {
        month: lang === "en" ? "short" : "long",
        day: "numeric",
      }),
      yearMonth: new Intl.DateTimeFormat(lang, {
        year: "numeric",
        month: "long",
      }),
      month: new Intl.DateTimeFormat(lang, { month: "long" }),
      week: new Intl.DateTimeFormat(lang, {
        weekday: lang === "en" ? "short" : "narrow",
      }),
    }),
    [lang],
  );
  const go = (day: number) => onChange({ basis, day });
  const turn = (delta: number) => {
    const target = monthOf(month, delta);
    go(months.get(target) ?? target);
  };
  const grid = useRef<HTMLDivElement>(null);
  const move = (event: React.KeyboardEvent, day: number) => {
    const offset = (
      { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 7, ArrowUp: -7 } as Record<
        string,
        number
      >
    )[event.key];
    if (!offset) return;
    event.preventDefault();
    const date = new Date(day);
    go(date.setDate(date.getDate() + offset));
    requestAnimationFrame(() =>
      grid.current
        ?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')
        ?.focus(),
    );
  };
  const jumps = Array.from(new Set([month, ...months.keys()])).sort(
    (a, b) => b - a,
  );
  return (
    <section className="material-calendar" aria-label={ui("资料日历")}>
      <div className="calendar-controls">
        <RubberSegment className="calendar-switch" index={basis === "added" ? 0 : 1} role="group" aria-label={ui("日期依据")}>
          {(["added", "modified"] as const).map((field) => (
            <button
              key={field}
              aria-pressed={basis === field}
              onClick={() => {
                if (basis !== field) onChange({ basis: field });
              }}
            >
              {field === "added" ? ui("加入时间") : ui("修改时间")}
            </button>
          ))}
        </RubberSegment>
        {days.has(0) && (
          <button
            className="calendar-unknown"
            aria-pressed={!active}
            onClick={() => go(0)}
          >
            {ui("日期未知")}
          </button>
        )}
        <span className="calendar-loaded" role="status">
          {tf("已加载 {0} / {1} 份资料", files.length, total)}
        </span>
        {hasMore && (
          <button disabled={loading} className="calendar-more" onClick={onMore}>
            {loading && <LoaderCircle size={14} className="spin" />}
            {ui("加载更多资料")}
          </button>
        )}
      </div>
      <div className="calendar-spread">
        <div className="calendar-month">
          <header>
            <label className="calendar-title">
              <strong>{labels.month.format(month)}</strong>
              <span>{new Date(month).getFullYear()}</span>
              <ChevronDown size={14} />
              <select
                aria-label={ui("跳转到有资料的月份")}
                value={month}
                onChange={(e) =>
                  go(months.get(+e.target.value) ?? +e.target.value)
                }
              >
                {jumps.map((value) => (
                  <option key={value} value={value}>
                    {labels.yearMonth.format(value)}
                  </option>
                ))}
              </select>
            </label>
            <div className="calendar-nav">
              <button aria-label={ui("上个月")} onClick={() => turn(-1)}>
                <ChevronLeft size={17} />
              </button>
              <button onClick={() => go(today)}>{ui("今天")}</button>
              <button aria-label={ui("下个月")} onClick={() => turn(1)}>
                <ChevronRight size={17} />
              </button>
            </div>
          </header>
          <div className="calendar-week" aria-hidden="true">
            {Array.from({ length: 7 }, (_, i) => (
              <span key={i}>
                {labels.week.format(new Date(2024, 0, i + 1))}
              </span>
            ))}
          </div>
          <div
            className="calendar-grid"
            ref={grid}
            style={{
              gridTemplateRows: `repeat(${cells.length / 7},minmax(0,1fr))`,
            }}
          >
            {cells.map((day, i) => {
              if (!day) return <span key={i} />;
              const group = days.get(day);
              const previews = group?.filter(visual).slice(0, 2) ?? [];
              const prints = previews.length ? previews : group?.slice(0, 2);
              const desc =
                labels.full.format(day) +
                " · " +
                tf("{0} 份资料", group?.length ?? 0);
              return (
                <button
                  key={day}
                  type="button"
                  aria-label={desc}
                  aria-pressed={active === day}
                  aria-current={day === today ? "date" : undefined}
                  tabIndex={day === (active || month) ? 0 : -1}
                  onKeyDown={(e) => move(e, day)}
                  onClick={() => go(day)}
                >
                  <span className="calendar-num">
                    {new Date(day).getDate()}
                  </span>
                  {group && (
                    <>
                      <small>{group.length > 1 ? group.length : ""}</small>
                      <span className="calendar-prints" aria-hidden="true">
                        {prints?.map((f) => (
                          <span key={f.id}>
                            <Print file={f} />
                          </span>
                        ))}
                      </span>
                    </>
                  )}
                </button>
              );
            })}
          </div>
        </div>
        <div className="calendar-day">
          <header aria-live="polite">
            <h2>
              {active
                ? labels.short
                    .formatToParts(active)
                    .map(({ type, value }) =>
                      type === "literal" && lang === "zh-CN" ? (
                        <span key={value}>{value}</span>
                      ) : (
                        value
                      ),
                    )
                : ui("日期未知")}
            </h2>
            <span className="calendar-day-count">
              {tf("{0} 份资料", items.length)}
            </span>
          </header>
          <div className="calendar-scroll" key={basis + active}>
            {items.length > 0 ? (
              <ContactSheet
                items={items}
                selected={selected}
                onSelect={onSelect}
                onOpen={onOpen}
              />
            ) : (
              <div className="calendar-empty">
                {loading ? (
                  <LoaderCircle size={24} className="spin" />
                ) : (
                  <CalendarDays size={28} strokeWidth={1.4} />
                )}
                <p>
                  {loading
                    ? ui("正在更新资料")
                    : hasMore
                      ? ui("已加载的资料中没有这一天的记录")
                      : ui("这一天没有资料")}
                </p>
                {latest !== 0 && (
                  <button className="calendar-more" onClick={() => go(latest)}>
                    {ui("回到最近有资料的一天")}
                  </button>
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}
