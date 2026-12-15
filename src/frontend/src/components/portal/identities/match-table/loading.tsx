import { useTranslation } from "react-i18next";

import { Checkbox, Skeleton, Table, TableBody, TableCell, TableRow } from "@gears-frontx/ui-kit";

import { MatchHeader } from "./header";
import { CELL, NARROW_ROW } from "./layout";

const LOADING_ROWS = 6;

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
