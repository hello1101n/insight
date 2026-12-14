import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef } from "react";
import { useTranslation } from "react-i18next";

import { Item } from "@gears-frontx/ui-kit";
import { useAutoLoadOnScroll } from "@/hooks/use-auto-load-on-scroll";
import { type ListHandle, useKeyboardList } from "@/lib/identities/use-keyboard-list";

const SECTION_PX = 40;
const ROW_PX = 60;
const NEXT_PAGE_KEY = "next-page";

export interface PickSection<T> {
  label: string;
  note?: string;
  rows: readonly T[];
  footer?: React.ReactNode;
}

interface NextPage {
  hasNext: boolean;
  loading: boolean;
  load: () => void;
}

type Entry<T> =
  | { kind: "section"; key: string; label: string; note?: string }
  | { kind: "row"; key: string; row: T }
  | { kind: "footer"; key: string; footer: React.ReactNode }
  | { kind: "next"; key: string };

function listEntries<T extends { key: string }>(
  sections: readonly PickSection<T>[],
  hasNext: boolean,
): Entry<T>[] {
  const listed = sections
    .filter((section) => section.rows.length > 0)
    .flatMap((section, index): Entry<T>[] => [
      { kind: "section", key: `section:${index}`, label: section.label, note: section.note },
      ...section.rows.map((row) => ({ kind: "row", key: row.key, row }) as const),
      ...(section.footer
        ? [{ kind: "footer", key: `footer:${index}`, footer: section.footer } as const]
        : []),
    ]);
  return hasNext ? [...listed, { kind: "next", key: NEXT_PAGE_KEY }] : listed;
}

export function PickList<T extends { key: string }>({
  ref,
  label,
  sections,
  selectedKey,
  selectOnArrow,
  onSelect,
  onOpen,
  renderRow,
  next,
}: {
  ref?: React.Ref<ListHandle>;
  label: string;
  sections: readonly PickSection<T>[];
  selectedKey: string | null;
  selectOnArrow: boolean;
  onSelect: (key: string) => void;
  onOpen: (key: string) => void;
  renderRow: (row: T) => React.ReactNode;
  next: NextPage;
}) {
  const { t } = useTranslation();
  const scroller = useRef<HTMLDivElement>(null);
  const entries = listEntries(sections, next.hasNext);
  const keys = entries.flatMap((entry) => (entry.kind === "row" ? [entry.key] : []));
  const marker = useAutoLoadOnScroll({
    hasNextPage: next.hasNext,
    isFetchingNextPage: next.loading,
    fetchNextPage: next.load,
    root: scroller,
  });

  const virtualizer = useVirtualizer({
    count: entries.length,
    getScrollElement: () => scroller.current,
    estimateSize: (index) => (entries[index]?.kind === "row" ? ROW_PX : SECTION_PX),
    overscan: 10,
    getItemKey: (index) => entries[index]?.key ?? index,
  });
  const rowProps = useKeyboardList({
    ref,
    scroller,
    virtualizer,
    keys,
    indexOf: (key) => entries.findIndex((entry) => entry.key === key),
    selectedKey,
    selectOnArrow,
    onSelect,
    onOpen,
  });

  const show = (entry: Entry<T>) => {
    switch (entry.kind) {
      case "section":
        return (
          <div className="px-2 pt-3 pb-1">
            <p className="truncate text-xs font-medium text-muted-foreground">{entry.label}</p>
            {entry.note ? <p className="pt-1 text-xs text-muted-foreground">{entry.note}</p> : null}
          </div>
        );

      case "row":
        return (
          <div className="px-2 py-0.5">
            <Item
              size="sm"
              render={
                <button
                  type="button"
                  aria-current={entry.key === selectedKey ? "true" : undefined}
                  onClick={() => onSelect(entry.key)}
                  {...rowProps(entry.key)}
                />
              }
            >
              {renderRow(entry.row)}
            </Item>
          </div>
        );

      case "footer":
        return <div className="px-2 py-0.5">{entry.footer}</div>;

      case "next":
        return (
          <p ref={marker} aria-live="polite" className="p-2 text-sm text-muted-foreground">
            {next.loading ? t("identities.list.loading_more") : null}
          </p>
        );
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
          const entry = entries[item.index];
          if (!entry) return null;
          return (
            <div
              key={item.key}
              data-index={item.index}
              ref={virtualizer.measureElement}
              className="absolute inset-x-0 top-0"
              style={{ transform: `translateY(${item.start}px)` }}
            >
              {show(entry)}
            </div>
          );
        })}
      </div>
    </div>
  );
}
