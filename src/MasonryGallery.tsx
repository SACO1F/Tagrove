import { t as ui, tf } from "./i18n";
import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type RefObject,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Star, AlertCircle } from "lucide-react";
import { type LocalFile, statusNames, date } from "./api";
import { Preview, previewKey, previewRatio } from "./preview";
import { isOfficePreview } from "./OfficeReader";
import { TagSource } from "./TagSource";
import { tagTone, tagStyle } from "./tagColors";
import { ContentSnippet } from "./TextIndex";
import { SelectionCheck, useTagArrival } from "./microMotion";

function GalleryCard({
  file,
  index,
  selected,
  onSizeChange,
  onSelect,
  onOpen,
}: {
  file: LocalFile;
  index: number;
  selected: boolean;
  onSizeChange: (index: number, height: number) => void;
  onSelect: (file: LocalFile, event: MouseEvent) => void;
  onOpen: (file: LocalFile) => void;
}) {
  const [ratio, setRatio] = useState(() => previewRatio(file));
  const card = useRef<HTMLButtonElement>(null);
  useTagArrival(card, file.id, file.tags);
  const visual = file.kind === "image" || file.kind === "pdf";
  const tags = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    // Loading a preview can change its ratio without re-rendering the gallery.
    // Update positions in the same commit, before the newly taller image paints.
    if (card.current) onSizeChange(index, card.current.offsetHeight);
  }, [ratio, index, onSizeChange, file.contentMatch?.snippet]);
  return (
    <>
      <button
        ref={card}
        data-file-id={file.id}
        className={`file-card masonry-card ${selected ? "is-selected" : ""} ${file.status !== "available" ? "is-unavailable" : ""}`}
        role="option"
        aria-label={file.name}
        aria-selected={selected}
        onClick={(event) => onSelect(file, event)}
        onDoubleClick={() => onOpen(file)}
        onKeyDown={(event) => {
          const list = tags.current;
          if (
            list &&
            list.scrollHeight > list.clientHeight &&
            !event.ctrlKey &&
            !event.metaKey &&
            !event.altKey &&
            (event.key === "ArrowDown" || event.key === "ArrowUp")
          ) {
            event.preventDefault();
            event.stopPropagation();
            list.scrollBy(0, event.key === "ArrowDown" ? 48 : -48);
          }
        }}
      >
        <span className="masonry-art" style={{ aspectRatio: ratio }}>
          {file.kind === "text" &&
          file.status === "available" &&
          !isOfficePreview(file) ? (
            <span className="archive-leaf" aria-hidden="true">
              <span>
                {file.extension.toUpperCase()}
                <time>{date(file.modified)}</time>
              </span>
              <strong>{file.name.replace(/\.[^.]+$/, "")}</strong>
              <small>
                {file.note ||
                  file.tags
                    .slice(0, 3)
                    .map((tag) => tag.name)
                    .join(" · ")}
              </small>
            </span>
          ) : (
            <Preview
              file={file}
              onDimensions={(width, height) => {
                if (width > 0 && height > 0) setRatio(width / height);
              }}
            />
          )}
          <SelectionCheck checked={selected} />
          {file.tags.some((t) => t.source === "ai" && !t.ai?.confirmed) && (
            <span
              className="gallery-ai-mark"
              data-tooltip={ui("包含 AI 标注，选中文件可确认或重新识别")}
            >
              ✦ AI
            </span>
          )}
          {file.favorite && (
            <span className="favorite-mark">
              <Star size={13} fill="currentColor" />
            </span>
          )}
          {file.status !== "available" && (
            <span className="gallery-status">
              <AlertCircle size={13} />
              {statusNames[file.status]}
            </span>
          )}
          <span
            className="gallery-caption"
            role="region"
            aria-label={tf("{0}的全部标签", file.name)}
          >
            <span className="file-name">{file.name}</span>
            {file.tags.length > 0 && (
              <span className="gallery-tags" ref={tags}>
                {file.tags.map((tag) => (
                  <span
                    style={tagStyle(tag.id)}
                    className={`gallery-tag tag-color tone-${tagTone(tag.id)}`}
                    key={tag.id}
                    data-motion-tag={tag.id}
                  >
                    <span>{tag.name}</span>
                    <TagSource tag={tag} />
                  </span>
                ))}
              </span>
            )}
          </span>
        </span>
        {!visual && (
          <span className="gallery-document-name">
            <span className="gallery-document-title">{file.name}</span>
          </span>
        )}
        <ContentSnippet file={file} />
      </button>
    </>
  );
}

export function MasonryGallery({
  files,
  scroll,
  width,
  columns,
  gap,
  selected,
  onSelect,
  onOpen,
  initialOffset,
  measurements,
  focusRequest,
  motionSnapshot,
  liveResize,
}: {
  files: LocalFile[];
  scroll: RefObject<HTMLDivElement | null>;
  width: number;
  columns: number;
  gap: number;
  selected: string[];
  onSelect: (file: LocalFile, event: MouseEvent) => void;
  onOpen: (file: LocalFile) => void;
  initialOffset: number;
  measurements: RefObject<Map<string, { width: number; height: number }>>;
  focusRequest: RefObject<string | undefined>;
  motionSnapshot: RefObject<Map<string, DOMRect>>;
  liveResize: RefObject<boolean>;
}) {
  const columnWidth = Math.max(1, (width - gap * (columns - 1)) / columns);
  const gallery = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer<HTMLDivElement, HTMLDivElement>({
    count: files.length,
    getScrollElement: () => scroll.current,
    initialOffset,
    getItemKey: (index) =>
      `${files[index].id}:${files[index].revision}:${files[index].identity}:${files[index].status}`,
    estimateSize: (index) => {
      const file = files[index];
      const cached = measurements.current.get(previewKey(file));
      if (cached && Math.abs(cached.width - columnWidth) < 1)
        return cached.height;
      return (
        columnWidth / previewRatio(file) +
        (file.kind === "image" || file.kind === "pdf" ? 0 : 44)
      );
    },
    lanes: columns,
    laneAssignmentMode: "estimate",
    gap,
    overscan: columns * 2,
  });
  // Width transitions remeasure many cards above the viewport. Automatic
  // per-card scroll compensation accumulates across open/close cycles.
  // Keep the user-controlled offset while the masonry geometry is rebuilt.
  virtual.shouldAdjustScrollPositionOnItemSizeChange = () => false;
  const onSizeChange = useCallback(
    (index: number, height: number) => {
      measurements.current.set(previewKey(files[index]), {
        width: columnWidth,
        height,
      });
      if (measurements.current.size > 1000)
        measurements.current.delete(measurements.current.keys().next().value!);
      virtual.resizeItem(index, height);
    },
    [virtual, files, columnWidth, measurements],
  );
  useLayoutEffect(() => {
    // Width changes update heights, not lane identity. Resetting measure()
    // each frame also cleared lane assignments and made cards jump sideways.
    // The virtualizer resets lanes itself when the column count changes.
    virtual.getTotalSize();
    files.forEach((file, index) => {
      const cached = measurements.current.get(previewKey(file));
      const height =
        cached && Math.abs(cached.width - columnWidth) < 1
          ? cached.height
          : Math.min(1200, Math.max(64, columnWidth / previewRatio(file))) +
            (file.kind === "image" || file.kind === "pdf" ? 0 : 44);
      virtual.resizeItem(index, height);
    });
    gallery.current
      ?.querySelectorAll<HTMLDivElement>(".masonry-item")
      .forEach((element) => {
        // Read directly even while scrolling; measureElement may use its cache
        // or defer to ResizeObserver during a user scroll.
        virtual.resizeItem(Number(element.dataset.index), element.offsetHeight);
      });
  }, [columnWidth, columns, gap, virtual, files, measurements]);
  useLayoutEffect(() => {
    const requested = focusRequest.current;
    focusRequest.current = undefined;
    if (requested) {
      const index = files.findIndex((file) => file.id === requested);
      if (index >= 0)
        virtual.scrollToIndex(index, { align: "center", behavior: "auto" });
    }
    const snapshot = new Map(motionSnapshot.current);
    motionSnapshot.current.clear();
    if (
      liveResize.current ||
      !snapshot.size ||
      matchMedia("(prefers-reduced-motion: reduce)").matches
    )
      return;
    const animations: Animation[] = [];
    {
      // Install FLIP transforms before paint, not on the following frame.
      // Batch geometry reads; use one transform per card, without child layers.
      const moves = Array.from(
        gallery.current?.querySelectorAll<HTMLButtonElement>(".masonry-card") ??
          [],
      ).flatMap((card) => {
        const before = snapshot.get(card.dataset.fileId || "");
        if (!before) return [];
        const after = card.getBoundingClientRect();
        const x = before.left - after.left,
          y = before.top - after.top;
        return after.width > 0 &&
          after.height > 0 &&
          (Math.abs(x) > 1 ||
            Math.abs(y) > 1 ||
            Math.abs(before.width - after.width) > 1 ||
            Math.abs(before.height - after.height) > 1)
          ? [
              {
                card,
                x,
                y,
                sx: before.width / after.width,
                sy: before.height / after.height,
              },
            ]
          : [];
      });
      for (const { card, x, y, sx, sy } of moves) {
        animations.push(
          card.animate(
            [
              {
                transformOrigin: "top left",
                transform: `translate(${x}px, ${y}px) scale(${sx}, ${sy})`,
              },
              {
                transformOrigin: "top left",
                transform: "translate(0, 0) scale(1, 1)",
              },
            ],
            { duration: 260, easing: "cubic-bezier(.42,0,.58,1)" },
          ),
        );
      }
    }
    return () => {
      animations.forEach((animation) => animation.cancel());
    };
  }, [
    columnWidth,
    columns,
    gap,
    virtual,
    focusRequest,
    motionSnapshot,
    liveResize,
  ]);
  return (
    <div
      ref={gallery}
      className="masonry-space"
      data-columns={columns}
      style={{ height: virtual.getTotalSize() }}
    >
      {virtual.getVirtualItems().map((item) => (
        <div
          key={item.key}
          ref={virtual.measureElement}
          data-index={item.index}
          data-lane={item.lane}
          className="masonry-item"
          style={{
            width: columnWidth,
            transform: `translate(${item.lane * (columnWidth + gap)}px, ${item.start}px)`,
          }}
        >
          <GalleryCard
            file={files[item.index]}
            index={item.index}
            onSizeChange={onSizeChange}
            selected={selected.includes(files[item.index].id)}
            onSelect={onSelect}
            onOpen={onOpen}
          />
        </div>
      ))}
    </div>
  );
}
