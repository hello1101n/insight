import type {
  DashboardWidget,
  MetricResult,
  RunOptions,
  StatWidget,
} from "@/api/custom-client";
import {
  ALL_TIME,
  previousOptions,
  readsLastPeriod,
} from "@/lib/custom/board-range";
import { frontxAnswer, type FrontxAnswer } from "@/lib/custom/frontx-board";

export interface CellRuns {
  drawn: RunOptions | undefined;
  previous?: RunOptions;
  periods?: RunOptions;
}

export interface CellResults {
  drawn: MetricResult;
  previous?: MetricResult | null;
  periods?: MetricResult | null;
}

export function cellRuns(
  widget: DashboardWidget,
  options: RunOptions | undefined
): CellRuns {
  const periods =
    widget.body.type === "stat" && widget.clock
      ? { range: options?.range ?? ALL_TIME, bucket: true }
      : undefined;
  if (readsLastPeriod(widget)) return { drawn: periods };

  return {
    drawn: options,
    previous: previousOptions(widget.body, options),
    periods,
  };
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
    const period = (row: unknown[] | undefined) =>
      answer({ ...results.drawn, rows: row ? [row] : [] });
    return {
      ...period(periods.at(-1)),
      ...(body.compare ? { previous: period(periods.at(-2)) } : {}),
      ...sparkline(periods, results.drawn, body),
    };
  }

  const { previous, periods } = results;
  return {
    ...answer(results.drawn),
    ...(previous === undefined
      ? {}
      : { previous: previous && answer(previous) }),
    ...(periods ? sparkline(completePeriods(periods), periods, body) : {}),
  };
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

// INVARIANT: a period without rows is a row of nulls, and a period with several rows keeps its first, the row an unbucketed stat reads.
function completePeriods({
  columns,
  rows,
  periods = [],
}: MetricResult): unknown[][] {
  if (rows.length === 0) return [];

  const blank = columns.map(() => null);
  return periods
    .filter((period) => period.complete)
    .map(({ row }) => (row === null ? blank : rows[row]));
}
