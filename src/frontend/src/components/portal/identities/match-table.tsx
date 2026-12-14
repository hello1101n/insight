import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { MoveConfirm } from "@/components/portal/identities/move-confirm";
import { rowActionProps } from "@/components/portal/identities/row-action";
import { RowMenu } from "@/components/portal/identities/row-menu";
import { RowPersonPicker } from "@/components/portal/identities/row-person-picker";
import {
  Badge,
  Button,
  Checkbox,
  Item,
  ItemContent,
  ItemDescription,
  ItemTitle,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@gears-frontx/ui-kit";
import type { Decision } from "@/lib/identities/decision";
import type { MatchRow, RowAction } from "@/lib/identities/match-rows";
import { singlePress } from "@/lib/identities/single-press";
import { useShellLayout } from "@/lib/portal/use-shell-layout";

const ROW_PX = 72;
const STACKED_ROW_PX = 120;
const LOAD_AHEAD_ROWS = 10;

// A narrow row stacks: the account and its menu on line 1, the picker and the button on line 2.
const CELL = {
  check: "flex w-10 shrink-0 items-center max-md:border-b-0",
  account: "flex min-w-0 items-center max-md:border-b-0 md:basis-0 md:flex-1",
  person: "flex min-w-0 flex-1 items-center max-md:order-1 md:w-72 md:flex-none",
  action: "flex shrink-0 items-center max-md:order-1 md:w-32",
  more: "flex w-16 shrink-0 items-center justify-end max-md:border-b-0 md:w-12",
} as const;
const ACCOUNT_BASIS = {
  ticked: "basis-[calc(100%-6.5rem)]",
  plain: "basis-[calc(100%-4rem)]",
} as const;

const ACTION_LABEL = {
  confirm: { text: "identities.table.confirm", name: "identities.table.confirm_row" },
  assign: { text: "identities.table.assign", name: "identities.table.assign_row" },
  move: { text: "identities.table.assign", name: "identities.table.assign_row" },
  choose_first: { text: "identities.table.assign", name: "identities.table.assign_row" },
  not_a_person: { text: "identities.table.not_a_person", name: "identities.table.not_a_person_row" },
} as const satisfies Record<RowAction["kind"], { text: string; name: string }>;

type MoveAction = Extract<RowAction, { kind: "move" }>;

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
  onPick: (row: MatchRow, person: PersonSummary) => void;
  onDecide: (row: MatchRow, decision: Decision) => void;
  onOpen: (row: MatchRow) => void;
}

interface MatchTableProps extends RowHandlers {
  label: string;
  rows: readonly MatchRow[];
  ticks?: Ticks;
  selected?: string | null;
  next?: NextPage;
}

export function MatchTable({
  label,
  rows,
  ticks,
  selected = null,
  next,
  ...handlers
}: MatchTableProps) {
  const { t } = useTranslation();
  const stacked = useShellLayout() === "phone";
  // WORKAROUND: the virtualizer reads its scroll element on render, and a ref never re-renders.
  const [viewport, setViewport] = useState<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => viewport,
    estimateSize: () => (stacked ? STACKED_ROW_PX : ROW_PX),
    overscan: 10,
    getItemKey: (index) => rows[index]?.key ?? index,
  });
  const items = virtualizer.getVirtualItems();
  const lastShown = items.at(-1)?.index ?? -1;

  useEffect(() => {
    if (!next?.hasNext || next.loading || lastShown < rows.length - LOAD_AHEAD_ROWS) return;
    next.load();
  });

  const ticked = ticks ? rows.filter(ticks.isChecked).length : 0;
  const accountCell = `${CELL.account} ${ticks ? ACCOUNT_BASIS.ticked : ACCOUNT_BASIS.plain}`;

  return (
    <Table
      label={label}
      // INVARIANT: compact cells grow with their content, so `measureElement` reads the real height of a flex row.
      density="compact"
      containerRef={setViewport}
      containerClassName="min-h-0 flex-1 overflow-auto rounded-md border"
      className="grid min-w-full"
    >
      <TableHeader className="sticky top-0 z-10 grid bg-background">
        <TableRow className="flex w-full">
          {ticks ? (
            <TableHead className={CELL.check}>
              <Checkbox
                checked={ticked > 0 && ticked === rows.length}
                indeterminate={ticked > 0 && ticked < rows.length}
                onCheckedChange={(on) => ticks.onCheck(rows, on)}
                aria-label={t("identities.table.select_all")}
              />
            </TableHead>
          ) : null}
          <TableHead className={accountCell}>{t("identities.table.account")}</TableHead>
          <TableHead className={`${CELL.person} max-md:hidden`}>
            {t("identities.table.person")}
          </TableHead>
          <TableHead className={`${CELL.action} max-md:hidden`}>
            <span className="sr-only">{t("identities.table.action")}</span>
          </TableHead>
          <TableHead className={`${CELL.more} max-md:hidden`}>
            <span className="sr-only">{t("identities.table.more_column")}</span>
          </TableHead>
        </TableRow>
      </TableHeader>
      <TableBody className="relative grid" style={{ height: virtualizer.getTotalSize() }}>
        {items.map((item) => {
          const row = rows[item.index];
          if (!row) return null;
          return (
            <TableRow
              key={item.key}
              data-index={item.index}
              data-state={row.key === selected ? "selected" : undefined}
              ref={virtualizer.measureElement}
              className="absolute top-0 left-0 flex w-full flex-wrap md:flex-nowrap"
              style={{ transform: `translateY(${item.start}px)` }}
            >
              {ticks ? (
                <TableCell className={CELL.check}>
                  <Checkbox
                    checked={ticks.isChecked(row)}
                    onCheckedChange={(on) => ticks.onCheck([row], on)}
                    aria-label={t("identities.review.select_row", { label: row.label })}
                  />
                </TableCell>
              ) : null}
              <MatchCells row={row} accountCell={accountCell} {...handlers} />
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
  );
}

function MatchCells({
  row,
  accountCell,
  running,
  deciding,
  onPick,
  onDecide,
  onOpen,
}: RowHandlers & { row: MatchRow; accountCell: string }) {
  const { t } = useTranslation();
  const [picking, setPicking] = useState(false);
  const [moving, setMoving] = useState<{ row: MatchRow; move: MoveAction } | null>(null);
  const { key, label, action } = row;

  const press = (pressed: RowAction) => {
    switch (pressed.kind) {
      case "choose_first":
        setPicking(true);
        return;
      case "move":
        setMoving({ row, move: pressed });
        return;
      case "confirm":
      case "assign":
      case "not_a_person":
        onDecide(row, pressed.decision);
    }
  };

  return (
    <>
      <TableCell className={accountCell}>
        <Item
          size="xs"
          className="min-w-0 flex-1"
          render={<button type="button" aria-haspopup="dialog" onClick={() => onOpen(row)} />}
        >
          <ItemContent>
            <ItemTitle className="select-text">{label}</ItemTitle>
            <ItemDescription lineClamp="none" className="truncate">
              {row.detail}
            </ItemDescription>
          </ItemContent>
          {row.inactive ? (
            <Badge variant="secondary">{t("identities.review.inactive")}</Badge>
          ) : null}
        </Item>
      </TableCell>
      <TableCell className={CELL.person}>
        <RowPersonPicker
          row={row}
          open={picking}
          onOpenChange={setPicking}
          onPick={(person) => onPick(row, person)}
        />
      </TableCell>
      <TableCell className={CELL.action}>
        {action ? (
          <Button
            type="button"
            size="sm"
            variant="secondary"
            disabled={running}
            focusableWhenDisabled
            loading={deciding === key}
            aria-label={t(ACTION_LABEL[action.kind].name, { label })}
            {...rowActionProps(key)}
            {...singlePress(() => press(action))}
          >
            {t(ACTION_LABEL[action.kind].text)}
          </Button>
        ) : null}
        {moving ? (
          <MoveConfirm
            label={moving.row.label}
            from={moving.move.from}
            to={moving.move.to}
            count={moving.move.count}
            running={running}
            onConfirm={() => {
              setMoving(null);
              onDecide(moving.row, { kind: "assign", person: moving.move.to });
            }}
            onClose={() => setMoving(null)}
          />
        ) : null}
      </TableCell>
      <TableCell className={CELL.more}>
        <RowMenu
          row={row}
          running={running}
          onDecide={(decision) => onDecide(row, decision)}
          onOpen={() => onOpen(row)}
        />
      </TableCell>
    </>
  );
}
