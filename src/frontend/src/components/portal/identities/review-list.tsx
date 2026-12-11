import { useVirtualizer } from "@tanstack/react-virtual";
import { useMemo, useRef, useState } from "react";
import type { TFunction } from "i18next";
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
import { type ListHandle, useKeyboardList } from "@/lib/identities/use-keyboard-list";

const SECTION_PX = 40;
const ROW_PX = 60;

type Entry =
  | { kind: "section"; section: ReviewSection }
  | { kind: "row"; row: ReviewRow };

function entryKey(entry: Entry): string {
  return entry.kind === "row" ? entry.row.key : `section:${entry.section.reason}`;
}

function rowDetail(row: ReviewRow, t: TFunction): string {
  const [only] = row.accounts;
  if (row.accounts.length === 1 && only) {
    return row.label === only.account_id ? only.source : sourceLabel(only);
  }
  const sources = [...new Set(row.accounts.map((account) => account.source))].join(", ");
  return t("identities.review.row_accounts", { count: row.accounts.length, sources });
}

export function ReviewList({
  ref,
  sections,
  selectedKey,
  selectOnArrow,
  checked,
  onSelect,
  onCheck,
  onOpen,
}: {
  ref?: React.Ref<ListHandle>;
  sections: readonly ReviewSection[];
  selectedKey: string | null;
  selectOnArrow: boolean;
  checked: ReadonlySet<string>;
  onSelect: (key: string) => void;
  onCheck: (keys: readonly string[], on: boolean) => void;
  onOpen: (key: string) => void;
}) {
  const { t } = useTranslation();
  const scroller = useRef<HTMLDivElement>(null);
  const [spoken, setSpoken] = useState("");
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

  const rowProps = useKeyboardList({
    ref,
    scroller,
    virtualizer,
    keys: rowKeys,
    indexOf: (key) => entries.findIndex((entry) => entryKey(entry) === key),
    selectedKey,
    selectOnArrow,
    onSelect,
    onOpen,
    onSpace: (key) => {
      const on = !checked.has(key);
      const entry = entries.find((each) => entryKey(each) === key);
      const label = entry?.kind === "row" ? entry.row.label : key;
      onCheck([key], on);
      setSpoken(t(on ? "identities.review.ticked_row" : "identities.review.unticked_row", { label }));
    },
  });

  return (
    <div
      ref={scroller}
      role="region"
      aria-label={t("identities.review.list")}
      className="min-h-0 flex-1 overflow-y-auto"
    >
      <p role="status" className="sr-only">
        {spoken}
      </p>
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
                  checked={checked.has(entry.row.key)}
                  detail={rowDetail(entry.row, t)}
                  keyboard={rowProps(entry.row.key)}
                  onSelect={() => onSelect(entry.row.key)}
                  onCheck={(on) => onCheck([entry.row.key], on)}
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
  checked,
  detail,
  keyboard,
  onSelect,
  onCheck,
}: {
  row: ReviewRow;
  selected: boolean;
  checked: boolean;
  detail: string;
  keyboard: React.ButtonHTMLAttributes<HTMLButtonElement>;
  onSelect: () => void;
  onCheck: (on: boolean) => void;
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
            aria-current={selected ? "true" : undefined}
            onClick={onSelect}
            {...keyboard}
          />
        }
      >
        <ItemContent>
          <ItemTitle>
            {row.label}
            {checked ? (
              <span className="sr-only">{`, ${t("identities.review.ticked")}`}</span>
            ) : null}
          </ItemTitle>
          <ItemDescription lineClamp="none" className="truncate">
            {detail}
          </ItemDescription>
        </ItemContent>
        {row.accounts.some(isInactive) ? (
          <Badge variant="secondary">{t("identities.review.inactive")}</Badge>
        ) : null}
      </Item>
    </div>
  );
}
