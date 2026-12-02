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
import { bucketStart, nextBucket, rangeWindow } from "@/lib/custom/time-range";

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

const BUCKET = "bucket";

// INVARIANT: the service writes a bucket as the UTC date and hour its period starts at.
const BUCKET_START = /^(\d{4})-(\d{2})-(\d{2})(?:[ T](\d{2}))?/;

const periodsRange = (options: RunOptions | undefined) =>
  options?.range ?? ALL_TIME;

export function cellRuns(
  widget: DashboardWidget,
  options: RunOptions | undefined
): CellRuns {
  const periods =
    widget.body.type === "stat" && widget.clock
      ? { range: periodsRange(options), bucket: true }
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
  options: RunOptions | undefined,
  results: CellResults,
  now: number
): FrontxAnswer {
  const { body } = widget;
  const answer = (result: MetricResult) => frontxAnswer(result, body);
  if (body.type !== "stat") return answer(results.drawn);

  const range = periodsRange(options);
  if (readsLastPeriod(widget)) {
    const periods = completePeriods(results.drawn, range, now);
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
    ...(periods
      ? sparkline(completePeriods(periods, range, now), periods, body)
      : {}),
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

function bucketOf(value: unknown): number | undefined {
  const parts = typeof value === "string" ? BUCKET_START.exec(value) : null;
  if (!parts) return undefined;

  const [, year, month, day, hour = "0"] = parts;
  return Date.UTC(Number(year), Number(month) - 1, Number(day), Number(hour));
}

// INVARIANT: a period counts once its whole bucket is inside the range, so the bucket a rolling range starts in and the one that holds now drop out.
// INVARIANT: a period without rows is a row of nulls, and a period with several rows keeps the first, the row an unbucketed stat reads.
function completePeriods(
  result: MetricResult,
  range: string,
  now: number
): unknown[][] {
  const window = rangeWindow(range, now);
  const at = result.columns.indexOf(BUCKET);
  if (!window || at < 0) return [];

  const rows = new Map<number, unknown[]>();
  for (const row of result.rows) {
    const start = bucketOf(row[at]);
    if (start !== undefined && !rows.has(start)) rows.set(start, row);
  }
  if (rows.size === 0) return [];

  const { from, to, grain } = window;
  const opening = bucketStart(from ?? Math.min(...rows.keys()), grain);
  const first =
    from !== undefined && opening < from ? nextBucket(opening, grain) : opening;
  const blank = result.columns.map(() => null);

  const periods: unknown[][] = [];
  for (
    let start = first;
    nextBucket(start, grain) <= to;
    start = nextBucket(start, grain)
  ) {
    periods.push(rows.get(start) ?? blank);
  }
  return periods;
}
