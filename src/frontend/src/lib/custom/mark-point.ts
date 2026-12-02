import type { PickedMark } from "@gears-frontx/frontx-dashboard-root/contract";

import type { MetricResult, Widget } from "@/api/custom-client";
import { frontxAnswer, type FrontxAnswer } from "@/lib/custom/frontx-board";
import { dailyBuckets } from "@/lib/custom/time-range";

/** The rows behind one mark of a chart: each column the mark stands for and the value a row holds there. */
export type MarkPoint = readonly { column: string; value: unknown }[];

type Row = Record<string, unknown>;

// INVARIANT: this is the DATE rule of the calendar transform in frontx-board.ts, so the calendar days count the same rows.
const DATE = /^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])/;

// INVARIANT: each branch reads the rows in the order the widget's transform in frontx-board.ts delivers them, so a picked row of the values table names the same row here.
export function markPoint(
  widget: Widget,
  result: MetricResult,
  mark: PickedMark,
  range?: string
): MarkPoint | undefined {
  const answer = frontxAnswer(result, widget);
  const rows = answer.rows.map((row) =>
    Object.fromEntries(answer.columns.map((name, at) => [name, row[at]]))
  );
  const picked = (list: Row[], columns: (string | undefined)[]) => {
    const row = list.at(mark.row);
    return row && pointOf(row, columns);
  };

  switch (widget.type) {
    case "line":
    case "area":
    case "bar":
      if (widget.series === undefined) return picked(rows, [widget.x]);
      return seriesPoint(answer, rows, mark, widget.x, widget.series);
    case "heatmap":
      if (widget.y !== undefined) return picked(rows, [widget.x, widget.y]);
      if (!dailyBuckets(range)) return picked(rows, [widget.x]);
      return picked(
        rows.filter((row) => isDate(row[widget.x])),
        [widget.x]
      );
    case "pie":
      return picked(rows, [widget.label]);
    case "treemap":
      return picked(rowsOf(answer, answer.shownRows), [
        widget.label,
        widget.group,
      ]);
    case "scatter": {
      const named = [widget.label, widget.series].filter(Boolean);
      return picked(
        scatterRows(answer, rows, widget),
        named.length > 0 ? named : [widget.x, widget.y]
      );
    }
    default:
      return undefined;
  }
}

function pointOf(row: Row, columns: (string | undefined)[]): MarkPoint {
  return columns
    .filter((column): column is string => column !== undefined)
    .map((column) => ({ column, value: row[column] }));
}

function isDate(value: unknown): boolean {
  return typeof value === "string" && DATE.test(value);
}

function rowsOf(answer: FrontxAnswer, list: unknown[][]): Row[] {
  return list.map((row) =>
    Object.fromEntries(answer.columns.map((name, at) => [name, row[at]]))
  );
}

// Every series carries every x in row order, so a picked row is an x place, and a picked series is one distinct series value.
function seriesPoint(
  answer: FrontxAnswer,
  rows: Row[],
  mark: PickedMark,
  x: string,
  series: string
): MarkPoint | undefined {
  const places = [...new Set(rows.map((row) => row[x]))];
  if (mark.row >= places.length) return undefined;

  const place = { column: x, value: places[mark.row] };
  const values = answer.distinct[series] ?? [];
  if (mark.series === undefined || mark.series >= values.length) return [place];
  return [place, { column: series, value: values[mark.series] }];
}

function scatterRows(
  answer: FrontxAnswer,
  rows: Row[],
  widget: Widget & { type: "scatter" }
): Row[] {
  const drawn = rows.filter(
    (row) => row[widget.x] != null && row[widget.y] != null
  );
  const { series } = widget;
  if (series === undefined) return drawn;

  return (answer.distinct[series] ?? []).flatMap((value) =>
    drawn.filter((row) => row[series] === value)
  );
}

function sameValue(held: unknown, wanted: unknown): boolean {
  if (held == null || wanted == null) return held == null && wanted == null;

  const both = [Number(held), Number(wanted)];
  const numeric = typeof held === "number" || typeof wanted === "number";
  if (numeric && both.every(Number.isFinite)) return both[0] === both[1];

  return String(held) === String(wanted);
}

/** Whether a row holds the point's value in each of the point's columns. */
export function holdsPoint(values: Row, point: MarkPoint): boolean {
  return point.every(({ column, value }) => sameValue(values[column], value));
}

const DAY_START = /^(\d{4}-\d{2}-\d{2})[ T]00:00(:00(\.0+)?)?(Z|[+-]00:?00)?$/;

/** The point as a reader names it: each value, a bucket start as its day, a null as a dash. */
export function pointText(point: MarkPoint): string {
  return point
    .map(({ value }) => {
      if (value == null) return "—";
      const text = String(value);
      return DAY_START.exec(text)?.[1] ?? text;
    })
    .join(" · ");
}
