import { useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useImperativeHandle, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Item } from "@gears-frontx/ui-kit";
import { useAutoLoadOnScroll } from "@/hooks/use-auto-load-on-scroll";

const ROW_PX = 60;
const NEXT_PAGE_KEY = "next-page";

export interface PickListHandle {
  focusRow: (key: string) => void;
}

export interface NextPage {
  hasNext: boolean;
  loading: boolean;
  load: () => void;
}

export function PickList<T>({
  ref,
  label,
  rows,
  rowKey,
  selectedKey,
  onSelect,
  onOpen,
  renderRow,
  next,
}: {
  ref?: React.Ref<PickListHandle>;
  label: string;
  rows: readonly T[];
  rowKey: (row: T) => string;
  selectedKey: string | null;
  onSelect: (key: string) => void;
  onOpen: (key: string) => void;
  renderRow: (row: T) => React.ReactNode;
  next: NextPage;
}) {
  const { t } = useTranslation();
  const scroller = useRef<HTMLDivElement>(null);
  const keys = useMemo(() => rows.map(rowKey), [rows, rowKey]);
  const tabStop = selectedKey !== null && keys.includes(selectedKey) ? selectedKey : keys[0];
  const marker = useAutoLoadOnScroll({
    hasNextPage: next.hasNext,
    isFetchingNextPage: next.loading,
    fetchNextPage: next.load,
    root: scroller,
  });

  const virtualizer = useVirtualizer({
    count: rows.length + (next.hasNext ? 1 : 0),
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_PX,
    overscan: 10,
    getItemKey: (index) => keys[index] ?? NEXT_PAGE_KEY,
  });

  const focusRow = useCallback(
    (key: string) => {
      const index = keys.indexOf(key);
      if (index === -1) return;
      virtualizer.scrollToIndex(index, { align: "auto" });
      requestAnimationFrame(() =>
        scroller.current
          ?.querySelector<HTMLElement>(`[data-pick-row="${CSS.escape(key)}"]`)
          ?.focus(),
      );
    },
    [keys, virtualizer],
  );
  useImperativeHandle(ref, () => ({ focusRow }), [focusRow]);

  const onRowKey = (event: React.KeyboardEvent<HTMLElement>, key: string) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const target = keys[keys.indexOf(key) + (event.key === "ArrowDown" ? 1 : -1)];
      if (target === undefined) return;
      onSelect(target);
      focusRow(target);
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      onOpen(key);
    }
  };

  return (
    <div
      ref={scroller}
      role="region"
      aria-label={label}
      className="min-h-0 flex-1 overflow-y-auto"
    >
      <div className="relative w-full" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map((item) => {
          const key = keys[item.index];
          const row = rows[item.index];
          return (
            <div
              key={item.key}
              data-index={item.index}
              ref={virtualizer.measureElement}
              className="absolute inset-x-0 top-0 px-2 py-0.5"
              style={{ transform: `translateY(${item.start}px)` }}
            >
              {key === undefined || row === undefined ? (
                <p ref={marker} aria-live="polite" className="p-2 text-sm text-muted-foreground">
                  {next.loading ? t("identities.list.loading_more") : null}
                </p>
              ) : (
                <Item
                  size="sm"
                  render={
                    <button
                      type="button"
                      data-pick-row={key}
                      aria-current={key === selectedKey ? "true" : undefined}
                      tabIndex={key === tabStop ? 0 : -1}
                      onClick={() => onSelect(key)}
                      onKeyDown={(event) => onRowKey(event, key)}
                    />
                  }
                >
                  {renderRow(row)}
                </Item>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
