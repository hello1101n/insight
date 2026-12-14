import { useVirtualizer } from "@tanstack/react-virtual";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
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

const CELL = {
  check: "flex w-10 shrink-0 items-center",
  account: "flex min-w-0 basis-[calc(100%-2.5rem)] items-center md:basis-0 md:flex-1",
  person: "flex min-w-0 flex-1 items-center max-md:pl-10 md:w-72 md:flex-none",
  action: "flex w-32 shrink-0 items-center",
  more: "flex w-12 shrink-0 items-center justify-end",
} as const;

const ACTION_LABEL = {
  confirm: "identities.table.confirm",
  assign: "identities.table.assign",
  choose_first: "identities.table.assign",
  not_a_person: "identities.table.not_a_person",
} as const satisfies Record<RowAction["kind"], string>;

export interface MatchTableProps {
  rows: readonly MatchRow[];
  checked: ReadonlySet<string>;
  running: boolean;
  deciding: string | null;
  onCheck: (keys: readonly string[], on: boolean) => void;
  onPick: (key: string, person: PersonSummary) => void;
  onDecide: (row: MatchRow, decision: Decision) => void;
  onOpen: (row: MatchRow) => void;
}

export function MatchTable({ rows, checked, onCheck, ...rowProps }: MatchTableProps) {
  const { t } = useTranslation();
  const stacked = useShellLayout() === "phone";
  // WORKAROUND: the virtualizer reads its scroll element on render, and a ref never re-renders.
  const [viewport, setViewport] = useState<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => viewport,
    estimateSize: () => (stacked ? STACKED_ROW_PX : ROW_PX),
    overscan: 10,
    getItemKey: (index) => rows[index]?.review.key ?? index,
  });

  const keys = rows.map((row) => row.review.key);
  const ticked = keys.filter((key) => checked.has(key)).length;

  return (
    <Table
      label={t("identities.table.label")}
      // INVARIANT: compact cells grow with their content, so `measureElement` reads the real height of a flex row.
      density="compact"
      containerRef={setViewport}
      containerClassName="min-h-0 flex-1 overflow-auto rounded-md border"
      className="grid min-w-full"
    >
      <TableHeader className="sticky top-0 z-10 grid bg-background">
        <TableRow className="flex w-full">
          <TableHead className={CELL.check}>
            <Checkbox
              checked={ticked > 0 && ticked === keys.length}
              indeterminate={ticked > 0 && ticked < keys.length}
              onCheckedChange={(on) => onCheck(keys, on)}
              aria-label={t("identities.table.select_all")}
            />
          </TableHead>
          <TableHead className={CELL.account}>{t("identities.table.account")}</TableHead>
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
        {virtualizer.getVirtualItems().map((item) => {
          const row = rows[item.index];
          if (!row) return null;
          return (
            <TableRow
              key={item.key}
              data-index={item.index}
              ref={virtualizer.measureElement}
              className="absolute top-0 left-0 flex w-full flex-wrap md:flex-nowrap"
              style={{ transform: `translateY(${item.start}px)` }}
            >
              <MatchCells
                row={row}
                checked={checked.has(row.review.key)}
                onCheck={(on) => onCheck([row.review.key], on)}
                {...rowProps}
              />
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
  );
}

function MatchCells({
  row,
  checked,
  running,
  deciding,
  onCheck,
  onPick,
  onDecide,
  onOpen,
}: Omit<MatchTableProps, "rows" | "checked" | "onCheck"> & {
  row: MatchRow;
  checked: boolean;
  onCheck: (on: boolean) => void;
}) {
  const { t } = useTranslation();
  const reasonId = useId();
  const { key, label } = row.review;
  const { action } = row;

  return (
    <>
      <TableCell className={CELL.check}>
        <Checkbox
          checked={checked}
          onCheckedChange={onCheck}
          aria-label={t("identities.review.select_row", { label })}
        />
      </TableCell>
      <TableCell className={CELL.account}>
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
        <RowPersonPicker row={row} onPick={(person) => onPick(key, person)} />
      </TableCell>
      <TableCell className={CELL.action}>
        <Button
          type="button"
          size="sm"
          variant={action.kind === "not_a_person" ? "secondary" : "default"}
          disabled={running || action.kind === "choose_first"}
          focusableWhenDisabled
          loading={deciding === key}
          aria-describedby={action.kind === "choose_first" ? reasonId : undefined}
          {...rowActionProps(key)}
          {...singlePress(() => {
            if (action.kind !== "choose_first") onDecide(row, action.decision);
          })}
        >
          {t(ACTION_LABEL[action.kind])}
        </Button>
        {action.kind === "choose_first" ? (
          <span id={reasonId} className="sr-only">
            {t("identities.table.choose_first")}
          </span>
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
