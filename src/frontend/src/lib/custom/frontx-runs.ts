import type {
  DashboardWidget,
  MetricResult,
  StatWidget,
} from "@/api/custom-client";
import { readsLastPeriod } from "@/lib/custom/board-range";
import { frontxAnswer, type FrontxAnswer } from "@/lib/custom/frontx-board";
import { toRangeToken } from "@/lib/custom/time-range";

const NO_PERIODS = "The run answered rows without their periods.";

const MIDNIGHT = "T00:00:00Z";

export interface CellResults {
  drawn: MetricResult;
  previous?: MetricResult | null;
  periods?: MetricResult | null;
}

export function cellAnswer(
  widget: DashboardWidget,
  results: CellResults
): FrontxAnswer {
  const { body } = widget;
  const answer = (result: MetricResult) => frontxAnswer(result, body);
  if (body.type !== "stat") return answer(results.drawn);

  if (readsLastPeriod(widget)) {
    const periods = completePeriods(results.drawn);
    if (!periods) throw new Error(NO_PERIODS);
    const period = (row: unknown[] | undefined) =>
      answer({ ...results.drawn, rows: row ? [row] : [] });
    return {
      ...period(periods.at(-1)),
      ...(body.compare ? { previous: period(periods.at(-2)) } : {}),
      ...sparkline(periods, results.drawn, body),
    };
  }

  const { previous, periods } = results;
  const line = periods && completePeriods(periods);
  return {
    ...answer(results.drawn),
    ...(previous === undefined
      ? {}
      : { previous: previous && answer(previous) }),
    ...(periods && line ? sparkline(line, periods, body) : {}),
  };
}

const calendarDay = (instant: string) =>
  instant.endsWith(MIDNIGHT) ? instant.slice(0, -MIDNIGHT.length) : undefined;

export function lastPeriodRange({
  periods = [],
}: MetricResult): string | undefined {
  const last = periods.filter((period) => period.complete).at(-1);
  if (!last) return undefined;

  const from = calendarDay(last.start);
  const to = calendarDay(last.end);
  return from && to ? toRangeToken({ from, to }) : undefined;
}

function sparkline(
  periods: unknown[][],
  result: MetricResult,
  widget: StatWidget
): Pick<FrontxAnswer, "sparkline"> {
  const at = result.columns.indexOf(widget.value);
  const values = periods.map((row) => {
    const value = row[at] == null ? Number.NaN : Number(row[at]);
    return Number.isFinite(value) ? value : null;
  });

  return values.some((value) => value !== null) ? { sparkline: values } : {};
}

// INVARIANT: a period names the first row of its bucket, so rows are read period by period only when no two rows share a bucket.
function completePeriods({
  columns,
  rows,
  periods,
}: MetricResult): unknown[][] | undefined {
  if (rows.length === 0) return [];
  if (!periods) return undefined;
  if (periods.filter(({ row }) => row !== null).length !== rows.length)
    return undefined;

  const blank = columns.map(() => null);
  return periods
    .filter((period) => period.complete)
    .map(({ row }) => (row === null ? blank : rows[row]));
}
