import { describe, expect, it } from "vitest";

import type { Widget } from "@/api/custom-client";
import { chartChoices, chartKind } from "@/lib/custom/chart-types";

const METRIC_COLUMNS = ["day", "team", "deploys", "failures"];

const line: Widget = {
  type: "line",
  metric: "m",
  title: "Deploys",
  detail: "Per day",
  x: "day",
  y: "deploys",
  target: { value: 10 },
};
const stackedBar: Widget = {
  type: "bar",
  metric: "m",
  x: "day",
  y: "deploys",
  series: "team",
  labels: true,
  colors: { core: "info" },
};

const labelsOf = (widget: Widget) =>
  chartChoices(widget, METRIC_COLUMNS).map((choice) => choice.label);

const bodyOf = (widget: Widget, kind: string) =>
  chartChoices(widget, METRIC_COLUMNS).find((choice) => choice.kind === kind)
    ?.body;

describe("chartChoices", () => {
  it.each<[string, Widget, string[]]>([
    [
      "a line with no series",
      line,
      ["Line", "Area", "Bar", "Horizontal bar", "Pie", "Table"],
    ],
    [
      "a bar with a series",
      stackedBar,
      [
        "Line",
        "Area",
        "Stacked bar",
        "Horizontal stacked bar",
        "100% stacked bar",
        "Horizontal 100% stacked bar",
        "Treemap",
        "Heatmap",
        "Table",
      ],
    ],
    [
      "a pie",
      { type: "pie", metric: "m", label: "team", value: "deploys" },
      ["Line", "Area", "Bar", "Horizontal bar", "Pie", "Table"],
    ],
    [
      "a treemap with a group",
      {
        type: "treemap",
        metric: "m",
        label: "day",
        group: "team",
        value: "deploys",
      },
      [
        "Line",
        "Area",
        "Stacked bar",
        "Horizontal stacked bar",
        "100% stacked bar",
        "Horizontal 100% stacked bar",
        "Treemap",
        "Heatmap",
        "Table",
      ],
    ],
    [
      "a treemap with no group, its own kind among them",
      { type: "treemap", metric: "m", label: "team", value: "deploys" },
      ["Line", "Area", "Bar", "Horizontal bar", "Pie", "Treemap", "Table"],
    ],
    [
      "a calendar heatmap",
      { type: "heatmap", metric: "m", x: "day", value: "deploys" },
      ["Line", "Area", "Bar", "Horizontal bar", "Calendar heatmap", "Table"],
    ],
    ["a funnel", { type: "funnel", metric: "m", stages: ["a", "b"] }, []],
    ["a scatter", { type: "scatter", metric: "m", x: "a", y: "b" }, []],
    ["a stat", { type: "stat", metric: "m", value: "deploys" }, []],
    ["a table", { type: "table", metric: "m", columns: ["day"] }, []],
  ])("offers %s only the switches its columns fit", (_case, widget, labels) => {
    expect(labelsOf(widget)).toEqual(labels);
  });

  it.each<[string, Widget, string, Widget]>([
    [
      "a line to a bar, keeping its title, detail and target",
      line,
      "bar",
      {
        type: "bar",
        metric: "m",
        title: "Deploys",
        detail: "Per day",
        x: "day",
        y: "deploys",
        target: { value: 10 },
      },
    ],
    [
      "a line to a horizontal bar",
      line,
      "horizontal-bar",
      {
        type: "bar",
        metric: "m",
        title: "Deploys",
        detail: "Per day",
        x: "day",
        y: "deploys",
        target: { value: 10 },
        horizontal: true,
      },
    ],
    [
      "a line with no series to a pie, label from x and value from y",
      line,
      "pie",
      {
        type: "pie",
        metric: "m",
        title: "Deploys",
        detail: "Per day",
        label: "day",
        value: "deploys",
      },
    ],
    [
      "a stacked bar to an area, dropping what only a bar draws",
      stackedBar,
      "area",
      { type: "area", metric: "m", x: "day", y: "deploys", series: "team" },
    ],
    [
      "a stacked bar to a 100% stacked bar, keeping its labels and colors",
      stackedBar,
      "percent-bar",
      {
        type: "bar",
        metric: "m",
        x: "day",
        y: "deploys",
        series: "team",
        labels: true,
        colors: { core: "info" },
        stack: "percent",
      },
    ],
    [
      "a bar with a series to a treemap, label from x, group from the series and value from y",
      stackedBar,
      "treemap",
      {
        type: "treemap",
        metric: "m",
        label: "day",
        group: "team",
        value: "deploys",
      },
    ],
    [
      "a bar with a series to a heatmap grid, y from the series",
      stackedBar,
      "heatmap",
      { type: "heatmap", metric: "m", x: "day", y: "team", value: "deploys" },
    ],
    [
      "a calendar heatmap to a line over its bucket",
      { type: "heatmap", metric: "m", x: "day", value: "deploys" },
      "line",
      { type: "line", metric: "m", x: "day", y: "deploys" },
    ],
    [
      "any chart to a table of the metric's columns",
      line,
      "table",
      {
        type: "table",
        metric: "m",
        title: "Deploys",
        detail: "Per day",
        columns: METRIC_COLUMNS,
      },
    ],
  ])("switches %s", (_case, widget, kind, expected) => {
    expect(bodyOf(widget, kind)).toEqual(expected);
  });

  it("makes a table of the columns the chart draws when the metric's columns are not known", () => {
    const table = chartChoices(stackedBar, []).find(
      (choice) => choice.kind === "table"
    );

    expect(table?.body).toEqual({
      type: "table",
      metric: "m",
      columns: ["day", "team", "deploys"],
    });
  });
});

describe("chartKind", () => {
  it.each<[Widget, string | undefined]>([
    [line, "line"],
    [{ ...line, type: "area" }, "area"],
    [{ ...stackedBar, labels: undefined }, "bar"],
    [{ ...stackedBar, horizontal: true }, "horizontal-bar"],
    [{ ...stackedBar, stack: "percent" }, "percent-bar"],
    [
      { ...stackedBar, horizontal: true, stack: "percent" },
      "horizontal-percent-bar",
    ],
    [{ type: "pie", metric: "m", label: "a", value: "b" }, "pie"],
    [{ type: "heatmap", metric: "m", x: "a", value: "b" }, "calendar"],
    [{ type: "heatmap", metric: "m", x: "a", y: "c", value: "b" }, "heatmap"],
    [{ type: "stat", metric: "m", value: "b" }, undefined],
  ])("names the kind of %j as %s", (widget, kind) => {
    expect(chartKind(widget)).toBe(kind);
  });
});
