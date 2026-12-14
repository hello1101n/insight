import { useVirtualizer, type Virtualizer } from "@tanstack/react-virtual";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { MoveConfirm, type MoveDecision } from "@/components/portal/identities/move-confirm";
import { PersonCombobox } from "@/components/portal/identities/person-combobox";
import { rowActionProps, rowPickerProps } from "@/components/portal/identities/row-action";
import { RowMenu } from "@/components/portal/identities/row-menu";
import {
  Badge,
  Button,
  Checkbox,
  Skeleton,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@gears-frontx/ui-kit";
import type { Decision } from "@/lib/identities/decision";
import {
  askFirst,
  holdersChanged,
  type MatchRow,
  type Move,
  type RowAction,
} from "@/lib/identities/match-rows";
import { singlePress } from "@/lib/identities/single-press";
import { useShellLayout } from "@/lib/portal/use-shell-layout";

const ROW_PX = 53;
const STACKED_ROW_PX = 93;
const LOAD_AHEAD_ROWS = 10;
const LOADING_ROWS = 6;

// INVARIANT: 41.5rem is the check, person, action and more cells (40 + 224 + 112 + 48 px) plus 240 px of account; change it with them.
const NARROW_ROW = {
  ticked:
    "grid-cols-[auto_minmax(0,1fr)_auto_auto] [grid-template-areas:'check_account_account_more'_'person_person_action_action'] @min-[41.5rem]:flex",
  plain:
    "grid-cols-[minmax(0,1fr)_auto_auto] [grid-template-areas:'account_account_more'_'person_action_action'] @min-[41.5rem]:flex",
  inline: "grid-cols-[minmax(0,1fr)_auto] [grid-template-areas:'account_more'_'person_person'] @min-[41.5rem]:flex",
} as const;
const CELL = {
  check: "flex w-10 shrink-0 items-center [grid-area:check] @max-[41.5rem]:border-b-0",
  account: "flex min-w-0 flex-1 items-center [grid-area:account] @max-[41.5rem]:border-b-0",
  person:
    "flex min-w-0 items-center [grid-area:person] @max-[41.5rem]:pt-0 @min-[41.5rem]:w-56 @min-[41.5rem]:flex-none @4xl:w-72",
  action:
    "flex w-24 shrink-0 items-center justify-end px-2 [grid-area:action] @max-[41.5rem]:w-auto @max-[41.5rem]:pt-0",
  // INVARIANT: the person cell with its action inside is as wide as the person and action cells together.
  personWithAction:
    "flex min-w-0 items-center gap-2 [grid-area:person] @max-[41.5rem]:pt-0 @min-[41.5rem]:w-80 @min-[41.5rem]:flex-none @min-[41.5rem]:pe-2 @4xl:w-96",
  more: "flex w-12 shrink-0 items-center justify-end px-2 [grid-area:more] @max-[41.5rem]:border-b-0",
} as const;

const ACTION_LABEL = {
  confirm: { text: "identities.table.confirm", name: "identities.table.confirm_row" },
  assign: { text: "identities.table.assign", name: "identities.table.assign_row" },
  move: { text: "identities.table.assign", name: "identities.table.assign_row" },
  choose_first: { text: "identities.table.assign", name: "identities.table.assign_row" },
} as const satisfies Record<RowAction["kind"], { text: string; name: string }>;

const ACTION_VARIANT = {
  confirm: "default",
  assign: "default",
  move: "default",
  choose_first: "outline",
} as const satisfies Record<RowAction["kind"], "default" | "outline">;

type Moving = Move & { row: MatchRow; decision: MoveDecision };

interface Ticks {
  isChecked: (row: MatchRow) => boolean;
  onCheck: (rows: readonly MatchRow[], on: boolean) => void;
}

interface NextPage {
  hasNext: boolean;
  loading: boolean;
  load: () => void;
}

interface RowHandlers {
  running: boolean;
  deciding: string | null;
  onPick: (row: MatchRow, person: PersonSummary | null) => void;
  onDecide: (row: MatchRow, decision: Decision) => void;
  onOpen: (row: MatchRow) => void;
}

interface MatchTableProps extends RowHandlers {
  label: string;
  rows: readonly MatchRow[];
  ticks?: Ticks;
  inlineAction?: boolean;
  opened?: string | null;
  next?: NextPage;
  footer?: React.ReactNode;
  className?: string;
}

function scrollParent(element: HTMLElement): HTMLElement | null {
  for (let node = element.parentElement; node; node = node.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(node).overflowY)) return node;
  }
  return null;
}

function rowsOffset(table: HTMLElement | null, scroller: Element | null): number {
  const rows = table?.querySelector("tbody");
  if (!rows || !scroller) return 0;
  return rows.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
}

export function MatchTable({
  label,
  rows,
  ticks,
  inlineAction = false,
  opened = null,
  next,
  footer = null,
  className = "",
  ...handlers
}: MatchTableProps) {
  const { t } = useTranslation();
  const stacked = useShellLayout() === "phone";
  // WORKAROUND: the virtualizer reads its scroll element on render, and a ref never re-renders.
  const [viewport, setViewport] = useState<HTMLDivElement | null>(null);
  // INVARIANT: on a phone the table has no scroller of its own, so its rows follow the page scroll below what sits above them.
  const scroller = stacked && viewport ? scrollParent(viewport) : viewport;
  const [measuredTop, setMeasuredTop] = useState(0);
  const rowsTop = stacked ? measuredTop : 0;
  useLayoutEffect(() => {
    if (!stacked || !scroller) return;
    const measure = () => setMeasuredTop(rowsOffset(viewport, scroller));
    measure();
    if (typeof ResizeObserver === "undefined") return;
    // INVARIANT: content above the rows that changes size changes the size of the page content too.
    const observer = new ResizeObserver(measure);
    for (const child of scroller.children) observer.observe(child);
    return () => observer.disconnect();
  }, [stacked, viewport, scroller]);
  const [footerBox, setFooterBox] = useState<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    if (!stacked || !scroller || !footerBox) return;
    // SAFETY: the sticky footer covers the bottom of the page, so a control that takes the focus scrolls to above it.
    const pad = () => {
      scroller.style.scrollPaddingBottom = `${footerBox.offsetHeight}px`;
    };
    pad();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(pad);
    observer?.observe(footerBox);
    return () => {
      observer?.disconnect();
      scroller.style.scrollPaddingBottom = "";
    };
  }, [stacked, scroller, footerBox]);
  const virtualizerRef = useRef<Virtualizer<HTMLElement, Element>>(null);
  useLayoutEffect(() => {
    // INVARIANT: runs before the virtualizer's effect, which writes its offset into a new scroller; with none, it reads the new scroller's offset.
    if (virtualizerRef.current) virtualizerRef.current.scrollOffset = null;
  }, [scroller]);
  const virtualizer = useVirtualizer({
    count: rows.length,
    // INVARIANT: the virtualizer starts once its scroller is known, at that scroller's offset, so mounting never scrolls the page.
    enabled: scroller !== null,
    getScrollElement: () => scroller,
    initialOffset: () => scroller?.scrollTop ?? 0,
    scrollMargin: rowsTop,
    estimateSize: () => (stacked ? STACKED_ROW_PX : ROW_PX),
    overscan: 10,
    getItemKey: (index) => rows[index]?.key ?? index,
  });
  useLayoutEffect(() => {
    virtualizerRef.current = virtualizer;
  }, [virtualizer]);
  const items = virtualizer.getVirtualItems();
  const lastShown = items.at(-1)?.index ?? -1;

  useEffect(() => {
    if (!next?.hasNext || next.loading || lastShown < rows.length - LOAD_AHEAD_ROWS) return;
    next.load();
  });

  const ticked = ticks ? rows.filter(ticks.isChecked).length : 0;
  const layout = ticks ? NARROW_ROW.ticked : inlineAction ? NARROW_ROW.inline : NARROW_ROW.plain;

  return (
    // INVARIANT: the wrapper stays when the footer comes and goes, so the table keeps its scroll and focus.
    <div className="flex min-h-0 flex-col">
      <Table
        label={label}
        role="table"
        // INVARIANT: ARIA counts the header as row 1, so the data starts at 2.
        aria-rowcount={rows.length + 1}
        // INVARIANT: compact cells grow with their content, so `measureElement` reads the real height of a row.
        density="compact"
        containerRef={setViewport}
        containerClassName={`@container min-h-0 overflow-auto rounded-lg border max-md:overflow-visible ${footer ? "rounded-b-none" : ""} ${className}`}
        className="grid min-w-full"
      >
        <MatchHeader
          inlineAction={inlineAction}
          check={
            ticks ? (
              <Checkbox
                checked={ticked > 0 && ticked === rows.length}
                indeterminate={ticked > 0 && ticked < rows.length}
                onCheckedChange={(on) => ticks.onCheck(rows, on)}
                aria-label={t("identities.table.select_all")}
              />
            ) : null
          }
        />
        <TableBody role="rowgroup" className="relative grid" style={{ height: virtualizer.getTotalSize() }}>
          {items.map((item) => {
            const row = rows[item.index];
            if (!row) return null;
            const checked = ticks?.isChecked(row) ?? false;
            return (
              <TableRow
                key={item.key}
                role="row"
                aria-rowindex={item.index + 2}
                data-index={item.index}
                data-state={checked ? "selected" : undefined}
                ref={virtualizer.measureElement}
                className={`absolute top-0 left-0 grid w-full ${layout}`}
                style={{ transform: `translateY(${item.start - rowsTop}px)` }}
              >
                {ticks ? (
                  <TableCell role="cell" className={CELL.check}>
                    <Checkbox
                      checked={checked}
                      onCheckedChange={(on) => ticks.onCheck([row], on)}
                      aria-label={t("identities.review.select_row", { label: row.label })}
                    />
                  </TableCell>
                ) : null}
                <MatchCells row={row} opened={row.key === opened} inlineAction={inlineAction} {...handlers} />
              </TableRow>
            );
          })}
        </TableBody>
      </Table>
      {footer ? (
        <div
          ref={setFooterBox}
          className="shrink-0 rounded-b-lg border border-t-0 bg-background px-4 py-1.5 max-md:sticky max-md:bottom-0 max-md:z-10"
        >
          {footer}
        </div>
      ) : null}
    </div>
  );
}

function MatchHeader({ check, inlineAction = false }: { check: React.ReactNode; inlineAction?: boolean }) {
  const { t } = useTranslation();
  return (
    <TableHeader role="rowgroup" className="grid md:sticky md:top-0 md:z-10 md:bg-background">
      <TableRow role="row" aria-rowindex={1} className="flex w-full">
        {check ? (
          <TableHead role="columnheader" className={CELL.check}>
            {check}
          </TableHead>
        ) : null}
        <TableHead role="columnheader" className={CELL.account}>
          {t("identities.table.account")}
        </TableHead>
        <TableHead
          role="columnheader"
          className={`${inlineAction ? CELL.personWithAction : CELL.person} @max-[41.5rem]:hidden`}
        >
          {t("identities.table.person")}
        </TableHead>
        {inlineAction ? null : (
          <TableHead role="columnheader" className={`${CELL.action} @max-[41.5rem]:hidden`}>
            <span className="sr-only">{t("identities.table.action")}</span>
          </TableHead>
        )}
        <TableHead role="columnheader" className={`${CELL.more} @max-[41.5rem]:hidden`}>
          <span className="sr-only">{t("identities.table.more_column")}</span>
        </TableHead>
      </TableRow>
    </TableHeader>
  );
}

export function MatchTableLoading({ label, ticks = false }: { label: string; ticks?: boolean }) {
  const { t } = useTranslation();
  return (
    <div role="status" className="flex min-h-0 flex-col">
      <span className="sr-only">{t("identities.table.loading")}</span>
      <Table
        label={label}
        aria-hidden
        density="compact"
        containerClassName="@container min-h-0 overflow-hidden rounded-lg border"
        className="grid min-w-full"
      >
        <MatchHeader check={ticks ? <Checkbox disabled aria-label={t("identities.table.select_all")} /> : null} />
        <TableBody className="grid">
          {Array.from({ length: LOADING_ROWS }, (_, index) => (
            <TableRow
              key={index}
              className={`grid w-full ${ticks ? NARROW_ROW.ticked : NARROW_ROW.plain}`}
            >
              {ticks ? (
                <TableCell className={CELL.check}>
                  <Skeleton className="size-4" />
                </TableCell>
              ) : null}
              <TableCell className={CELL.account}>
                <span className="flex flex-col gap-1 py-1">
                  <Skeleton className="h-3 w-40" />
                  <Skeleton className="h-3 w-56 max-w-full" />
                </span>
              </TableCell>
              <TableCell className={CELL.person}>
                <Skeleton className="h-8 w-full" />
              </TableCell>
              <TableCell className={CELL.action}>
                <Skeleton className="h-8 w-20" />
              </TableCell>
              <TableCell className={CELL.more} />
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  );
}

function MatchCells({
  row,
  opened,
  inlineAction,
  running,
  deciding,
  onPick,
  onDecide,
  onOpen,
}: RowHandlers & { row: MatchRow; opened: boolean; inlineAction: boolean }) {
  const { t } = useTranslation();
  const [picking, setPicking] = useState(false);
  const [moving, setMoving] = useState<Moving | null>(null);
  const { key, label, action } = row;
  if (moving && holdersChanged(moving.row.accounts, row.accounts)) setMoving(null);

  const ask = (decision: MoveDecision) => {
    const move = askFirst(row.accounts, decision, row.suggested.map(({ person }) => person));
    if (move) setMoving({ ...move, row, decision });
    else onDecide(row, decision);
  };
  const press = (pressed: RowAction) => {
    switch (pressed.kind) {
      case "choose_first":
        setPicking(true);
        return;
      case "move":
        setMoving({
          row,
          decision: { kind: "assign", person: pressed.to },
          from: pressed.from,
          count: pressed.count,
          among: pressed.among,
        });
        return;
      case "confirm":
      case "assign":
        onDecide(row, pressed.decision);
    }
  };

  const actionParts = (
    <>
      {action ? (
        <Button
          type="button"
          size="sm"
          variant={ACTION_VARIANT[action.kind]}
          disabled={running}
          focusableWhenDisabled
          loading={deciding === key}
          aria-label={t(ACTION_LABEL[action.kind].name, { label })}
          {...rowActionProps(key)}
          {...singlePress(() => press(action))}
        >
          {t(ACTION_LABEL[action.kind].text)}
        </Button>
      ) : inlineAction ? (
        // INVARIANT: the unseen button keeps the width of Assign, so a staged pick does not move the picker.
        <Button key="reserve" type="button" size="sm" tabIndex={-1} aria-hidden className="invisible">
          {t("identities.table.assign")}
        </Button>
      ) : null}
      {moving ? (
        <MoveConfirm
          label={moving.row.label}
          accounts={moving.row.accounts}
          decision={moving.decision}
          from={moving.from}
          count={moving.count}
          among={moving.among}
          running={running}
          onConfirm={() => {
            setMoving(null);
            onDecide(moving.row, moving.decision);
          }}
          onClose={() => setMoving(null)}
        />
      ) : null}
    </>
  );

  return (
    <>
      <TableCell role="cell" className={CELL.account}>
        <button
          type="button"
          aria-haspopup="dialog"
          aria-expanded={opened}
          title={`${label}\n${row.detail}`}
          className="flex min-w-0 flex-col items-start rounded-sm text-left select-text focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
          onClick={() => onOpen(row)}
        >
          {/* INVARIANT: the first line is as tall as a badge, so a row with a badge keeps the height of the others. */}
          <span className="flex h-5 max-w-full items-center gap-2">
            <span className="truncate font-medium hover:underline">{label}</span>
            {row.mark ? <Badge variant="outline">{row.mark}</Badge> : null}
          </span>
          <span className="max-w-full truncate text-muted-foreground">{row.detail}</span>
        </button>
      </TableCell>
      <TableCell role="cell" className={inlineAction ? CELL.personWithAction : CELL.person}>
        <PersonCombobox
          suggested={row.suggested}
          value={row.filled}
          label={t("identities.table.person_for", { label: row.subject })}
          placeholder={row.placeholder}
          shortPlaceholder={row.shortPlaceholder}
          accounts={row.accounts.length}
          open={picking}
          onOpenChange={setPicking}
          onPick={(person) => onPick(row, person)}
          onRevert={row.staged ? () => onPick(row, null) : undefined}
          offered={row.offered}
          triggerProps={rowPickerProps(row.key)}
        />
        {inlineAction ? actionParts : null}
      </TableCell>
      {inlineAction ? null : (
        <TableCell role="cell" className={CELL.action}>
          {actionParts}
        </TableCell>
      )}
      <TableCell role="cell" className={CELL.more}>
        <RowMenu
          row={row}
          running={running}
          onDecide={ask}
          onOpen={() => onOpen(row)}
        />
      </TableCell>
    </>
  );
}
