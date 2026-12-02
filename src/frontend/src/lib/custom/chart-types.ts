import type { BarWidget, Widget } from "@/api/custom-client";

export type ChartKind =
  | "line"
  | "area"
  | "bar"
  | "horizontal-bar"
  | "percent-bar"
  | "horizontal-percent-bar"
  | "pie"
  | "treemap"
  | "heatmap"
  | "calendar"
  | "table";

export interface ChartChoice {
  kind: ChartKind;
  label: string;
  body: Widget;
}

interface Plot {
  category: string;
  measure: string;
  series?: string;
  calendar?: boolean;
}

interface Shape {
  kind: ChartKind;
  label: (plot: Plot) => string;
  fits: (plot: Plot) => boolean;
  draw: (plot: Plot, from: Widget, columns: readonly string[]) => Widget;
}

const always = () => true;
const grouped = (plot: Plot) => plot.series !== undefined;

const SHAPES: readonly Shape[] = [
  {
    kind: "line",
    label: () => "Line",
    fits: always,
    draw: (plot, from) => ({ type: "line", ...cartesian(plot, from) }),
  },
  {
    kind: "area",
    label: () => "Area",
    fits: always,
    draw: (plot, from) => ({ type: "area", ...cartesian(plot, from) }),
  },
  {
    kind: "bar",
    label: (plot) => (grouped(plot) ? "Stacked bar" : "Bar"),
    fits: always,
    draw: (plot, from) => bar(plot, from, {}),
  },
  {
    kind: "horizontal-bar",
    label: (plot) =>
      grouped(plot) ? "Horizontal stacked bar" : "Horizontal bar",
    fits: always,
    draw: (plot, from) => bar(plot, from, { horizontal: true }),
  },
  {
    kind: "percent-bar",
    label: () => "100% stacked bar",
    fits: grouped,
    draw: (plot, from) => bar(plot, from, { stack: "percent" }),
  },
  {
    kind: "horizontal-percent-bar",
    label: () => "Horizontal 100% stacked bar",
    fits: grouped,
    draw: (plot, from) =>
      bar(plot, from, { horizontal: true, stack: "percent" }),
  },
  {
    kind: "pie",
    label: () => "Pie",
    fits: (plot) => !grouped(plot) && !plot.calendar,
    draw: (plot, from) => ({
      type: "pie",
      ...base(from),
      label: plot.category,
      value: plot.measure,
    }),
  },
  {
    kind: "treemap",
    label: () => "Treemap",
    fits: grouped,
    draw: (plot, from) => ({
      type: "treemap",
      ...base(from),
      label: plot.category,
      ...(plot.series === undefined ? {} : { group: plot.series }),
      value: plot.measure,
    }),
  },
  {
    kind: "heatmap",
    label: () => "Heatmap",
    fits: grouped,
    draw: (plot, from) => ({
      type: "heatmap",
      ...base(from),
      x: plot.category,
      y: plot.series,
      value: plot.measure,
    }),
  },
  {
    kind: "calendar",
    label: () => "Calendar heatmap",
    fits: (plot) => plot.calendar === true,
    draw: (plot, from) => ({
      type: "heatmap",
      ...base(from),
      x: plot.category,
      value: plot.measure,
    }),
  },
  {
    kind: "table",
    label: () => "Table",
    fits: always,
    draw: (plot, from, columns) => ({
      type: "table",
      ...base(from),
      columns:
        columns.length > 0
          ? [...columns]
          : [plot.category, plot.series, plot.measure].filter(
              (column) => column !== undefined
            ),
    }),
  },
];

export function chartChoices(
  widget: Widget,
  columns: readonly string[]
): ChartChoice[] {
  const plot = plotOf(widget);
  if (!plot) return [];

  const current = chartKind(widget);
  const offered = SHAPES.filter(
    (shape) => shape.kind === current || shape.fits(plot)
  );
  return offered.map((shape) => ({
    kind: shape.kind,
    label: shape.label(plot),
    body: shape.draw(plot, widget, columns),
  }));
}

export function chartKind(widget: Widget): ChartKind | undefined {
  switch (widget.type) {
    case "line":
    case "area":
    case "pie":
    case "treemap":
      return widget.type;
    case "bar":
      return widget.stack === "percent"
        ? widget.horizontal
          ? "horizontal-percent-bar"
          : "percent-bar"
        : widget.horizontal
          ? "horizontal-bar"
          : "bar";
    case "heatmap":
      return widget.y === undefined ? "calendar" : "heatmap";
    case "table":
    case "stat":
    case "funnel":
    case "scatter":
      return undefined;
  }
}

function plotOf(widget: Widget): Plot | undefined {
  switch (widget.type) {
    case "line":
    case "area":
    case "bar":
      return withSeries(widget.x, widget.y, widget.series);
    case "pie":
      return { category: widget.label, measure: widget.value };
    case "treemap":
      return withSeries(widget.label, widget.value, widget.group);
    case "heatmap":
      return widget.y === undefined
        ? { category: widget.x, measure: widget.value, calendar: true }
        : withSeries(widget.x, widget.value, widget.y);
    case "table":
    case "stat":
    case "funnel":
    case "scatter":
      return undefined;
  }
}

function withSeries(
  category: string,
  measure: string,
  series: string | undefined
): Plot {
  return series === undefined
    ? { category, measure }
    : { category, measure, series };
}

function base({ metric, title, detail }: Widget) {
  return {
    metric,
    ...(title === undefined ? {} : { title }),
    ...(detail === undefined ? {} : { detail }),
  };
}

function cartesian(plot: Plot, from: Widget) {
  const target = "target" in from ? from.target : undefined;

  return {
    ...base(from),
    x: plot.category,
    y: plot.measure,
    ...(plot.series === undefined ? {} : { series: plot.series }),
    ...(target === undefined ? {} : { target }),
  };
}

function bar(
  plot: Plot,
  from: Widget,
  shape: Pick<BarWidget, "horizontal" | "stack">
): BarWidget {
  const drawn = from.type === "bar" ? from : undefined;

  return {
    type: "bar",
    ...cartesian(plot, from),
    ...(drawn?.labels === undefined ? {} : { labels: drawn.labels }),
    ...(drawn?.colors === undefined ? {} : { colors: drawn.colors }),
    ...shape,
  };
}
