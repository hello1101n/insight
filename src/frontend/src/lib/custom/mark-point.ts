import type { PickedMark } from "@gears-frontx/frontx-dashboard-root/contract";

import type { DrilldownPoint, MetricResult, Widget } from "@/api/custom-client";
import { frontxAnswer, type FrontxAnswer } from "@/lib/custom/frontx-board";
import { dailyBuckets } from "@/lib/custom/time-range";

type Row = Record<string, unknown>;
type Role = keyof DrilldownPoint;

const ROLES: readonly Role[] = ["x", "y", "label", "group", "series"];

// INVARIANT: this is the DATE rule of the calendar transform in frontx-board.ts, so the calendar days count the same rows.
const DATE = /^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])/;

// INVARIANT: each branch reads the rows in the order the widget's transform in frontx-board.ts delivers them, so a picked row of the values table names the same row here.
export function markPoint(
  widget: Widget,
  result: MetricResult,
  mark: PickedMark,
  range?: string
): DrilldownPoint | undefined {
  const answer = frontxAnswer(result, widget);
  const rows = answer.rows.map((row) =>
    Object.fromEntries(answer.columns.map((name, at) => [name, row[at]]))
  );
  const picked = (
    list: Row[],
    roles: Partial<Record<Role, string | undefined>>
  ) => {
    const row = list.at(mark.row);
    return row && pointOf(row, roles);
  };

  switch (widget.type) {
    case "line":
    case "area":
    case "bar":
      if (widget.series === undefined) return picked(rows, { x: widget.x });
      return seriesPoint(answer, rows, mark, widget.x, widget.series);
    case "heatmap":
      if (widget.y !== undefined)
        return picked(rows, { x: widget.x, y: widget.y });
      if (!dailyBuckets(range)) return picked(rows, { x: widget.x });
      return picked(
        rows.filter((row) => isDate(row[widget.x])),
        { x: widget.x }
      );
    case "pie":
      return picked(rows, { label: widget.label });
    case "treemap":
      return picked(rowsOf(answer, answer.shownRows), {
        label: widget.label,
        group: widget.group,
      });
    case "scatter": {
      const named = widget.label !== undefined || widget.series !== undefined;
      return picked(
        scatterRows(answer, rows, widget),
        named
          ? { label: widget.label, series: widget.series }
          : { x: widget.x, y: widget.y }
      );
    }
    default:
      return undefined;
  }
}

function pointOf(
  row: Row,
  roles: Partial<Record<Role, string | undefined>>
): DrilldownPoint {
  return Object.fromEntries(
    ROLES.flatMap((role) => {
      const column = roles[role];
      return column === undefined ? [] : [[role, row[column]]];
    })
  );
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
): DrilldownPoint | undefined {
  const places = [...new Set(rows.map((row) => row[x]))];
  if (mark.row >= places.length) return undefined;

  const place = places[mark.row];
  const values = answer.distinct[series] ?? [];
  if (mark.series === undefined || mark.series >= values.length)
    return { x: place };
  return { x: place, series: values[mark.series] };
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

const DAY_START = /^(\d{4}-\d{2}-\d{2})[ T]00:00(:00(\.0+)?)?(Z|[+-]00:?00)?$/;

/** The point as a reader names it: each value, a bucket start as its day, a null as a dash. */
export function pointText(point: DrilldownPoint): string {
  return ROLES.filter((role) => role in point)
    .map((role) => {
      const value = point[role];
      if (value == null) return "—";
      const text = String(value);
      return DAY_START.exec(text)?.[1] ?? text;
    })
    .join(" · ");
}
