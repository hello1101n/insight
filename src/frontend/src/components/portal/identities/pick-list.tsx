import { useVirtualizer } from "@tanstack/react-virtual";
import { useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Item } from "@gears-frontx/ui-kit";
import { useAutoLoadOnScroll } from "@/hooks/use-auto-load-on-scroll";
import { type ListHandle, useKeyboardList } from "@/lib/identities/use-keyboard-list";

const ROW_PX = 60;
const NEXT_PAGE_KEY = "next-page";

interface NextPage {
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
  selectOnArrow,
  onSelect,
  onOpen,
  renderRow,
  next,
}: {
  ref?: React.Ref<ListHandle>;
  label: string;
  rows: readonly T[];
  rowKey: (row: T) => string;
  selectedKey: string | null;
  selectOnArrow: boolean;
  onSelect: (key: string) => void;
  onOpen: (key: string) => void;
  renderRow: (row: T) => React.ReactNode;
  next: NextPage;
}) {
  const { t } = useTranslation();
  const scroller = useRef<HTMLDivElement>(null);
  const keys = useMemo(() => rows.map(rowKey), [rows, rowKey]);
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
  const rowProps = useKeyboardList({
    ref,
    scroller,
    virtualizer,
    keys,
    indexOf: (key) => keys.indexOf(key),
    selectedKey,
    selectOnArrow,
    onSelect,
    onOpen,
  });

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
                      aria-current={key === selectedKey ? "true" : undefined}
                      onClick={() => onSelect(key)}
                      {...rowProps(key)}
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
