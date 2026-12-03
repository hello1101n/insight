import type {
  DashboardWidget,
  MetricResult,
  StatWidget,
} from "@/api/custom-client";
import {
  comparedChart,
  readsLastPeriod,
  type ComparedChart,
} from "@/lib/custom/board-range";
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
  if (comparedChart(body) && results.previous) {
    return {
      ...answer(results.drawn),
      previousRows: previousRows(results.drawn, results.previous, body),
    };
  }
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

const numberOf = (value: unknown): number | null => {
  const read = value == null ? Number.NaN : Number(value);
  return Number.isFinite(read) ? read : null;
};

const periodRows = ({ rows, periods }: MetricResult): (unknown[] | null)[] =>
  periods ? periods.map(({ row }) => (row === null ? null : rows[row])) : rows;

// INVARIANT: a compared chart draws a metric with one row per period, so the n-th period of the range lines up with the n-th period before it.
function previousRows(
  drawn: MetricResult,
  previous: MetricResult,
  chart: ComparedChart
): unknown[][] {
  const xAt = drawn.columns.indexOf(chart.x);
  const yAt = previous.columns.indexOf(chart.y);
  const before = periodRows(previous);
  const placeOf = new Map(
    periodRows(drawn).flatMap((row, place) => (row ? [[row, place]] : []))
  );

  return drawn.rows.map((row) => {
    const place = placeOf.get(row);
    return [
      row[xAt],
      place === undefined ? null : numberOf(before[place]?.[yAt]),
    ];
  });
}

// INVARIANT: the service lists periods only when each period has at most one row, so rows without periods cannot be read period by period.
function completePeriods({
  columns,
  rows,
  periods,
}: MetricResult): unknown[][] | undefined {
  if (rows.length === 0) return [];
  if (!periods) return undefined;

  const blank = columns.map(() => null);
  return periods
    .filter((period) => period.complete)
    .map(({ row }) => (row === null ? blank : rows[row]));
}
