import type { Dashboard as FrontxDashboard } from "@gears-frontx/frontx-dashboard-root/contract";
import { describe, expect, it } from "vitest";

import type { MetricResult, Widget } from "@/api/custom-client";
import { frontxAnswer, frontxBoard } from "@/lib/custom/frontx-board";

// WORKAROUND: the FrontX root runs transforms with this module, and the package does not export it.
import { compileTransform } from "../../../vendor/gears-frontx-templates/template-dashboard/src-app/mfe_packages/dashboard/src/runtime/cel";

import { holdsPoint, markPoint, pointText } from "./mark-point";

const result = (columns: string[], rows: unknown[][]): MetricResult => ({
  columns,
  rows,
});

const DAYS = result(
  ["bucket", "team", "deploys"],
  [
    ["2026-10-01", "web", 3],
    ["2026-10-01", "api", 1],
    ["2026-10-02", "web", 2],
  ]
);

describe("markPoint", () => {
  it.each<
    [
      string,
      Widget,
      MetricResult,
      Parameters<typeof markPoint>[2],
      string | undefined,
      Record<string, unknown> | undefined,
    ]
  >([
    [
      "a bar of one series names the x of its row",
      { type: "bar", metric: "m", x: "bucket", y: "deploys" },
      DAYS,
      { row: 2, series: 0, values: ["Oct 2", 2] },
      undefined,
      { bucket: "2026-10-02" },
    ],
    [
      "a stacked bar names its x place and its series value",
      { type: "bar", metric: "m", x: "bucket", y: "deploys", series: "team" },
      DAYS,
      { row: 1, series: 1, values: ["Oct 2", 0, 2] },
      undefined,
      { bucket: "2026-10-02", team: "web" },
    ],
    [
      "a line band of a series chart names its x place only",
      { type: "line", metric: "m", x: "bucket", y: "deploys", series: "team" },
      DAYS,
      { row: 0, values: ["Oct 1", 1, 3] },
      undefined,
      { bucket: "2026-10-01" },
    ],
    [
      "a null series value stays null",
      { type: "area", metric: "m", x: "bucket", y: "deploys", series: "team" },
      result(
        ["bucket", "team", "deploys"],
        [
          ["2026-10-01", null, 4],
          ["2026-10-01", "web", 1],
        ]
      ),
      { row: 0, series: 0, values: ["Oct 1", 4, 1] },
      undefined,
      { bucket: "2026-10-01", team: null },
    ],
    [
      "a pie slice names its label",
      { type: "pie", metric: "m", label: "team", value: "deploys" },
      DAYS,
      { row: 1, values: ["api", 1] },
      undefined,
      { team: "api" },
    ],
    [
      "a treemap tile names its label and group, among the largest tiles first",
      {
        type: "treemap",
        metric: "m",
        label: "team",
        value: "deploys",
        group: "bucket",
      },
      DAYS,
      { row: 1, values: ["web", "2026-10-02", 2] },
      undefined,
      { team: "web", bucket: "2026-10-02" },
    ],
    [
      "a heatmap cell names its x and y",
      {
        type: "heatmap",
        metric: "m",
        x: "bucket",
        y: "team",
        value: "deploys",
      },
      DAYS,
      { row: 1, values: ["Oct 1", "api", 1] },
      undefined,
      { bucket: "2026-10-01", team: "api" },
    ],
    [
      "a calendar day counts only the rows with a date",
      { type: "heatmap", metric: "m", x: "bucket", value: "deploys" },
      result(
        ["bucket", "deploys"],
        [
          ["unknown", 9],
          ["2026-10-01", 3],
          ["2026-10-02", 2],
        ]
      ),
      { row: 1, values: ["2026-10-02", 2] },
      "P7D",
      { bucket: "2026-10-02" },
    ],
    [
      "a heatmap drawn as bars over a long range names the x of its row",
      { type: "heatmap", metric: "m", x: "bucket", value: "deploys" },
      result(
        ["bucket", "deploys"],
        [
          ["unknown", 9],
          ["2026-10-01", 3],
        ]
      ),
      { row: 0, series: 0, values: ["unknown", 9] },
      "P1Y",
      { bucket: "unknown" },
    ],
    [
      "a scatter point names its label and series, counting the drawn points of earlier series",
      {
        type: "scatter",
        metric: "m",
        x: "files",
        y: "lines",
        series: "team",
        label: "repo",
      },
      result(
        ["repo", "team", "files", "lines"],
        [
          ["example-web", "web", 4, 10],
          ["example-api", "api", 2, null],
          ["example-cli", "api", 3, 7],
          ["example-app", "web", 5, 12],
        ]
      ),
      { row: 2, series: 1, values: ["web", "example-app", 5, 12] },
      undefined,
      { repo: "example-app", team: "web" },
    ],
    [
      "a scatter point with no label or series names its x and y",
      { type: "scatter", metric: "m", x: "files", y: "lines" },
      result(
        ["files", "lines"],
        [
          [4, 10],
          [null, 3],
          [5, 12],
        ]
      ),
      { row: 1, series: 0, values: ["lines", 5, 12] },
      undefined,
      { files: 5, lines: 12 },
    ],
    [
      "a row past the answer names nothing",
      { type: "pie", metric: "m", label: "team", value: "deploys" },
      DAYS,
      { row: 7, values: [] },
      undefined,
      undefined,
    ],
    [
      "a widget with no marks names nothing",
      { type: "stat", metric: "m", value: "deploys" },
      DAYS,
      { row: 0, values: [] },
      undefined,
      undefined,
    ],
  ])("%s", (_case, widget, answer, mark, range, expected) => {
    const point = markPoint(widget, answer, mark, range);
    expect(
      point &&
        Object.fromEntries(point.map(({ column, value }) => [column, value])),
      _case
    ).toEqual(expected);
  });
});

// The data the widget's own transform delivers, so a picked row is checked against what the chart draws.
function delivered(body: Widget, answer: MetricResult, range?: string) {
  const board = frontxBoard(
    "board",
    {
      name: "Board",
      body: { title: "", items: [{ widget: "w" }], time_ranges: ["P7D"] },
      tags: [],
      ownerPersonId: null,
      ownerName: null,
      access: "owner",
      visibility: null,
      folders: [],
      carries: false,
    },
    [{ id: "w", name: "w", body, clock: { field: "day", from: "metric" } }],
    range
  );
  const [cell] = (board.file.instances[0] as unknown as FrontxDashboard).layout
    .cells;
  const { transform } = cell.widget.data as { transform: string };
  return compileTransform(transform).evaluate({
    response: frontxAnswer(answer, body),
  }) as unknown;
}

const pointOf = (
  widget: Widget,
  answer: MetricResult,
  row: number,
  { series, range }: { series?: number; range?: string } = {}
) =>
  Object.fromEntries(
    (
      markPoint(
        widget,
        answer,
        { row, ...(series === undefined ? {} : { series }), values: [] },
        range
      ) ?? []
    ).map(({ column, value }) => [column, value])
  );

describe("markPoint against the delivered data", () => {
  it("names the series and the x place of each delivered stacked bar", () => {
    const stacked: Widget = {
      type: "bar",
      metric: "m",
      x: "bucket",
      y: "deploys",
      series: "team",
    };
    const { series } = delivered(stacked, DAYS) as {
      series: { name: string; points: { y: number | null }[] }[];
    };

    series.forEach(({ name, points }, index) =>
      points.forEach(({ y }, row) => {
        const { bucket, team } = pointOf(stacked, DAYS, row, { series: index });
        const sum = DAYS.rows
          .filter((held) => held[0] === bucket && held[1] === team)
          .reduce((total, held) => total + Number(held[2]), 0);
        expect(String(team), name).toBe(name);
        expect(y ?? 0, `${name} at ${String(bucket)}`).toBe(sum);
      })
    );
  });

  it("names the label and group of each delivered treemap item", () => {
    const treemap: Widget = {
      type: "treemap",
      metric: "m",
      label: "team",
      value: "deploys",
      group: "bucket",
    };
    const { items } = delivered(treemap, DAYS) as {
      items: { label: string; group: string }[];
    };

    items.forEach((item, row) =>
      expect(pointOf(treemap, DAYS, row)).toEqual({
        team: item.label,
        bucket: item.group,
      })
    );
  });

  it("names the day of each delivered calendar tile", () => {
    const calendar: Widget = {
      type: "heatmap",
      metric: "m",
      x: "bucket",
      value: "deploys",
    };
    const answer = result(
      ["bucket", "deploys"],
      [
        ["unknown", 9],
        ["2026-10-01 00:00:00", 3],
        ["2026-10-02 00:00:00", 2],
      ]
    );
    const { rows } = delivered(calendar, answer, "P7D") as {
      rows: { x: string }[];
    };

    rows.forEach(({ x }, row) =>
      expect(
        String(pointOf(calendar, answer, row, { range: "P7D" }).bucket).slice(
          0,
          10
        )
      ).toBe(x)
    );
  });

  it("names the label of each delivered scatter point, in series order", () => {
    const scatter: Widget = {
      type: "scatter",
      metric: "m",
      x: "files",
      y: "lines",
      series: "team",
      label: "repo",
    };
    const answer = result(
      ["repo", "team", "files", "lines"],
      [
        ["example-web", "web", 4, 10],
        ["example-api", "api", 2, null],
        ["example-cli", "api", 3, 7],
        ["example-app", "web", 5, 12],
      ]
    );
    const { series } = delivered(scatter, answer) as {
      series: { points: { label: string }[] }[];
    };
    const labels = series.flatMap(({ points }) =>
      points.map(({ label }) => label)
    );

    labels.forEach((label, row) =>
      expect(pointOf(scatter, answer, row).repo).toBe(label)
    );
  });
});

describe("holdsPoint", () => {
  const point = [
    { column: "bucket", value: "2026-10-01" },
    { column: "team", value: null },
    { column: "deploys", value: 3 },
  ];

  it.each<[string, Record<string, unknown>, boolean]>([
    [
      "a row with every value",
      { bucket: "2026-10-01", team: null, deploys: 3 },
      true,
    ],
    [
      "a number sent as text",
      { bucket: "2026-10-01", team: null, deploys: "3" },
      true,
    ],
    [
      "a row with another x",
      { bucket: "2026-10-02", team: null, deploys: 3 },
      false,
    ],
    [
      "a row with a series value in place of null",
      { bucket: "2026-10-01", team: "web", deploys: 3 },
      false,
    ],
  ])("matches %s as it should", (_case, values, holds) => {
    expect(holdsPoint(values, point), _case).toBe(holds);
  });
});

describe("pointText", () => {
  it("writes each value, a bucket start as its day and a null as a dash", () => {
    expect(
      pointText([
        { column: "bucket", value: "2026-10-01 00:00:00" },
        { column: "team", value: null },
        { column: "repo", value: "example-web" },
      ])
    ).toBe("2026-10-01 · — · example-web");
  });
});
