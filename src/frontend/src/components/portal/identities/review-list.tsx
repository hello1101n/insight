import { useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useImperativeHandle, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import {
  Badge,
  Checkbox,
  Item,
  ItemContent,
  ItemDescription,
  ItemTitle,
} from "@gears-frontx/ui-kit";
import {
  isInactive,
  type ReviewRow,
  type ReviewSection,
  sourceLabel,
} from "@/lib/identities/review-rows";

const SECTION_PX = 40;
const ROW_PX = 60;

export interface ReviewListHandle {
  focusRow: (key: string) => void;
}

type Entry =
  | { kind: "section"; section: ReviewSection }
  | { kind: "row"; row: ReviewRow };

function entryKey(entry: Entry): string {
  return entry.kind === "row" ? entry.row.key : `section:${entry.section.reason}`;
}

function rowDetail(row: ReviewRow, many: (count: number, sources: string) => string): string {
  const [only] = row.accounts;
  if (row.accounts.length === 1 && only) {
    return row.label === only.account_id ? only.source : sourceLabel(only);
  }
  const sources = [...new Set(row.accounts.map((account) => account.source))].join(", ");
  return many(row.accounts.length, sources);
}

export function ReviewList({
  ref,
  sections,
  selectedKey,
  checked,
  onSelect,
  onCheck,
  onOpen,
}: {
  ref?: React.Ref<ReviewListHandle>;
  sections: readonly ReviewSection[];
  selectedKey: string | null;
  checked: ReadonlySet<string>;
  onSelect: (key: string) => void;
  onCheck: (keys: readonly string[], on: boolean) => void;
  onOpen: (key: string) => void;
}) {
  const { t } = useTranslation();
  const scroller = useRef<HTMLDivElement>(null);
  const entries = useMemo<Entry[]>(
    () =>
      sections.flatMap((section) => [
        { kind: "section", section } as const,
        ...section.rows.map((row) => ({ kind: "row", row }) as const),
      ]),
    [sections],
  );
  const rowKeys = useMemo(
    () => entries.flatMap((entry) => (entry.kind === "row" ? [entry.row.key] : [])),
    [entries],
  );
  const tabStop = selectedKey !== null && rowKeys.includes(selectedKey) ? selectedKey : rowKeys[0];

  const virtualizer = useVirtualizer({
    count: entries.length,
    getScrollElement: () => scroller.current,
    estimateSize: (index) => (entries[index]?.kind === "section" ? SECTION_PX : ROW_PX),
    overscan: 10,
    getItemKey: (index) => {
      const entry = entries[index];
      return entry ? entryKey(entry) : index;
    },
  });

  const focusRow = useCallback(
    (key: string) => {
      const index = entries.findIndex((entry) => entry.kind === "row" && entry.row.key === key);
      if (index === -1) return;
      virtualizer.scrollToIndex(index, { align: "auto" });
      requestAnimationFrame(() =>
        scroller.current
          ?.querySelector<HTMLElement>(`[data-review-row="${CSS.escape(key)}"]`)
          ?.focus(),
      );
    },
    [entries, virtualizer],
  );
  useImperativeHandle(ref, () => ({ focusRow }), [focusRow]);

  const onRowKey = (event: React.KeyboardEvent<HTMLElement>, key: string) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = rowKeys[rowKeys.indexOf(key) + (event.key === "ArrowDown" ? 1 : -1)];
      if (next === undefined) return;
      onSelect(next);
      focusRow(next);
      return;
    }
    if (event.key === " ") {
      event.preventDefault();
      onCheck([key], !checked.has(key));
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
      aria-label={t("identities.review.list")}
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
              {entry.kind === "section" ? (
                <SectionHeader section={entry.section} checked={checked} onCheck={onCheck} />
              ) : (
                <RowLine
                  row={entry.row}
                  selected={entry.row.key === selectedKey}
                  tabStop={entry.row.key === tabStop}
                  checked={checked.has(entry.row.key)}
                  detail={rowDetail(entry.row, (count, sources) =>
                    t("identities.review.row_accounts", { count, sources }),
                  )}
                  onSelect={() => onSelect(entry.row.key)}
                  onCheck={(on) => onCheck([entry.row.key], on)}
                  onKeyDown={(event) => onRowKey(event, entry.row.key)}
                />
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function SectionHeader({
  section,
  checked,
  onCheck,
}: {
  section: ReviewSection;
  checked: ReadonlySet<string>;
  onCheck: (keys: readonly string[], on: boolean) => void;
}) {
  const { t } = useTranslation();
  const keys = section.rows.map((row) => row.key);
  const ticked = keys.filter((key) => checked.has(key)).length;
  const label = t(`identities.reasons.${section.reason}.section`);

  return (
    <div className="flex items-center gap-2 px-2 pt-3 pb-1">
      <Checkbox
        checked={ticked === keys.length}
        indeterminate={ticked > 0 && ticked < keys.length}
        onCheckedChange={(on) => onCheck(keys, on)}
        aria-label={t("identities.review.select_section", { section: label })}
      />
      <span className="truncate text-xs font-medium text-muted-foreground">
        {label} · {keys.length}
      </span>
    </div>
  );
}

function RowLine({
  row,
  selected,
  tabStop,
  checked,
  detail,
  onSelect,
  onCheck,
  onKeyDown,
}: {
  row: ReviewRow;
  selected: boolean;
  tabStop: boolean;
  checked: boolean;
  detail: string;
  onSelect: () => void;
  onCheck: (on: boolean) => void;
  onKeyDown: (event: React.KeyboardEvent<HTMLElement>) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex items-center gap-2 px-2 py-0.5">
      <Checkbox
        checked={checked}
        tabIndex={-1}
        onCheckedChange={onCheck}
        aria-label={t("identities.review.select_row", { label: row.label })}
      />
      <Item
        size="sm"
        className="min-w-0 flex-1"
        render={
          <button
            type="button"
            data-review-row={row.key}
            aria-current={selected ? "true" : undefined}
            tabIndex={tabStop ? 0 : -1}
            onClick={onSelect}
            onKeyDown={onKeyDown}
          />
        }
      >
        <ItemContent>
          <ItemTitle>{row.label}</ItemTitle>
          <ItemDescription lineClamp={1}>{detail}</ItemDescription>
        </ItemContent>
        {row.accounts.some(isInactive) ? (
          <Badge variant="secondary">{t("identities.review.inactive")}</Badge>
        ) : null}
      </Item>
    </div>
  );
}
