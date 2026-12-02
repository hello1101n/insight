import type { Dashboard as FrontxDashboard } from "@gears-frontx/frontx-dashboard-root/contract";
import { describe, expect, it } from "vitest";

import type {
  DashboardRead,
  DashboardWidget,
  MetricResult,
  RunOptions,
  StatWidget,
} from "@/api/custom-client";
import { frontxBoard } from "@/lib/custom/frontx-board";
import {
  cellAnswer,
  cellRuns,
  type CellResults,
} from "@/lib/custom/frontx-runs";

// WORKAROUND: the FrontX root runs transforms with this module, and the package does not export it.
import { compileTransform } from "../../../vendor/gears-frontx-templates/template-dashboard/src-app/mfe_packages/dashboard/src/runtime/cel";

const CLOCK = { field: "day", from: "metric" } as const;

const NOW = Date.parse("2026-11-18T15:30:00Z");

function stat(
  body: Partial<StatWidget> = {},
  {
    clock = CLOCK,
    percents = [],
  }: { clock?: DashboardWidget["clock"]; percents?: string[] } = {}
): DashboardWidget {
  return {
    id: "w",
    name: "w name",
    body: { type: "stat", metric: "m", value: "n", ...body },
    clock,
    percents,
  };
}

function read(range: string): DashboardRead {
  return {
    name: "Board",
    body: { title: "", items: [{ widget: "w" }], time_ranges: [range] },
    tags: [],
    ownerPersonId: null,
    ownerName: null,
    access: "owner",
    visibility: null,
    folders: [],
    carries: false,
  };
}

interface StatCell {
  render: Record<string, unknown>;
  data: { transform: string };
}

function cellOf(widget: DashboardWidget, range: string): StatCell {
  const board = frontxBoard("board", read(range), [widget], range);
  const [cell] = (board.file.instances[0] as unknown as FrontxDashboard).layout
    .cells;
  return cell.widget as unknown as StatCell;
}

function card(widget: DashboardWidget, range: string, results: CellResults) {
  const options: RunOptions = { range, bucket: false };
  const answer = cellAnswer(widget, options, results, NOW);
  return compileTransform(cellOf(widget, range).data.transform).evaluate({
    response: answer,
  });
}

const one = (value: unknown): MetricResult => ({
  columns: ["n"],
  rows: [[value]],
});

const days = (rows: unknown[][]): MetricResult => ({
  columns: ["bucket", "n"],
  rows,
});

const WEEK = days([
  ["2026-11-11 00:00:00", 4],
  ["2026-11-12 00:00:00", 10],
  ["2026-11-13 00:00:00", 12],
  ["2026-11-15 00:00:00", null],
  ["2026-11-16 00:00:00", 8],
  ["2026-11-17 00:00:00", 16],
  ["2026-11-18 00:00:00", 3],
]);

const WEEK_LINE = [10, 12, null, null, 8, 16];

describe("cellRuns", () => {
  const OVER_30_DAYS: RunOptions = { range: "P30D", bucket: false };

  it.each<[string, DashboardWidget, RunOptions | undefined, unknown]>([
    [
      "a chart runs what it draws and nothing else",
      {
        id: "w",
        name: "w",
        body: { type: "line", metric: "m", x: "bucket", y: "n" },
        clock: CLOCK,
      },
      { range: "P30D", bucket: true },
      { drawn: { range: "P30D", bucket: true } },
    ],
    [
      "a compared stat over its range runs the range, the previous period and the periods",
      stat({ compare: {} }),
      OVER_30_DAYS,
      {
        drawn: OVER_30_DAYS,
        previous: { ...OVER_30_DAYS, previous: true },
        periods: { range: "P30D", bucket: true },
      },
    ],
    [
      "a stat on a board with no range reads its periods over all time",
      stat(),
      undefined,
      { drawn: undefined, periods: { range: "inf", bucket: true } },
    ],
    [
      "a stat that shows its last period runs the periods alone",
      stat({ value_of: "last_period", compare: {} }),
      OVER_30_DAYS,
      { drawn: { range: "P30D", bucket: true } },
    ],
    [
      "a stat whose metric has no clock runs what it ran before",
      stat({ value_of: "last_period", compare: {} }, { clock: null }),
      OVER_30_DAYS,
      { drawn: OVER_30_DAYS, previous: { ...OVER_30_DAYS, previous: true } },
    ],
  ])("%s", (_, widget, options, expected) => {
    expect(cellRuns(widget, options)).toEqual(expected);
  });
});

describe("a stat card over its range", () => {
  const COMPARED = stat({ label: "runs", compare: {} });

  it("draws the complete periods of the range oldest first, with a gap for a period without a value", () => {
    expect(
      card(COMPARED, "P7D", {
        drawn: one(53),
        previous: one(40),
        periods: WEEK,
      })
    ).toEqual({ value: 53, reference_value: 40, sparkline: WEEK_LINE });
  });

  it("keeps its caption and compares with the previous period", () => {
    expect(cellOf(COMPARED, "P7D").render).toMatchObject({
      value_label: "runs",
      reference_label: "since the previous period",
    });
  });

  it.each<[string, DashboardWidget, CellResults]>([
    [
      "its metric has no clock",
      stat({ compare: {} }, { clock: null }),
      { drawn: one(53), previous: one(40) },
    ],
    [
      "the periods run fails",
      COMPARED,
      { drawn: one(53), previous: one(40), periods: null },
    ],
    [
      "the range has no periods",
      COMPARED,
      { drawn: one(53), previous: one(40), periods: days([]) },
    ],
    [
      "no complete period has a value",
      COMPARED,
      {
        drawn: one(53),
        previous: one(40),
        periods: days([["2026-11-18 00:00:00", 3]]),
      },
    ],
  ])("draws no sparkline when %s", (_, widget, results) => {
    expect(card(widget, "P7D", results)).toEqual({
      value: 53,
      reference_value: 40,
    });
  });
});

describe("a stat card over its last period", () => {
  const LAST = stat({ label: "runs", value_of: "last_period", compare: {} });

  it("shows the last complete period, its change from the period before, and the periods of the range", () => {
    expect(card(LAST, "P7D", { drawn: WEEK })).toEqual({
      value: 16,
      reference_value: 8,
      sparkline: WEEK_LINE,
    });
  });

  it.each<[string, DashboardWidget, string, Record<string, unknown>]>([
    [
      "names the period after its caption",
      LAST,
      "P7D",
      { value_label: "runs, last full day" },
    ],
    [
      "names the period alone without a caption",
      stat({ value_of: "last_period" }),
      "P1Y",
      { value_label: "Last full month" },
    ],
    [
      "compares with the period before by its grain",
      LAST,
      "PQC",
      {
        value_label: "runs, last full week",
        reference_label: "since the week before",
      },
    ],
    [
      "reads all time by month on a board with no range",
      LAST,
      "inf",
      { reference_label: "since the month before" },
    ],
  ])("%s", (_, widget, range, render) => {
    expect(cellOf(widget, range).render).toMatchObject(render);
  });

  it.each<[string, MetricResult, number, number | null]>([
    [
      "PDC",
      days([
        ["2026-11-17 22:00:00", 5],
        ["2026-11-17 23:00:00", 7],
      ]),
      7,
      5,
    ],
    [
      "PMC",
      days([
        ["2026-10-30 00:00:00", 3],
        ["2026-10-31 00:00:00", 4],
      ]),
      4,
      3,
    ],
    [
      "PQC",
      days([
        ["2026-06-29 00:00:00", 1],
        ["2026-09-14 00:00:00", 6],
        ["2026-09-21 00:00:00", 9],
        ["2026-09-28 00:00:00", 2],
      ]),
      9,
      6,
    ],
    [
      "P1Y",
      days([
        ["2026-09-01 00:00:00", 30],
        ["2026-10-01 00:00:00", 40],
        ["2026-11-01 00:00:00", 5],
      ]),
      40,
      30,
    ],
    [
      "inf",
      days([
        ["2026-08-01 00:00:00", 2],
        ["2026-10-01 00:00:00", 4],
        ["2026-11-01 00:00:00", 1],
      ]),
      4,
      null,
    ],
    [
      "2026-10-01/2026-10-03",
      days([
        ["2026-10-01", 2],
        ["2026-10-02", 6],
      ]),
      6,
      2,
    ],
  ])(
    "reads the last complete period of %s and the period before it",
    (range, periods, value, reference) => {
      expect(card(LAST, range, { drawn: periods })).toMatchObject({
        value,
        reference_value: reference,
      });
    }
  );

  it("shows a dash beside the sparkline when the last complete period has no rows", () => {
    const quiet = days(
      WEEK.rows.filter(([day]) => day !== "2026-11-17 00:00:00")
    );

    expect(card(LAST, "P7D", { drawn: quiet })).toMatchObject({
      value: null,
      sparkline: [10, 12, null, null, 8, null],
    });
  });

  it("shows no change when the period before is 0, since no change from it can be computed", () => {
    const flat = days([
      ["2026-11-16 00:00:00", 0],
      ["2026-11-17 00:00:00", 16],
    ]);

    expect(card(LAST, "P7D", { drawn: flat })).toMatchObject({
      value: 16,
      reference_value: null,
    });
  });

  it("shows the empty state when no period has rows", () => {
    expect(card(LAST, "P7D", { drawn: days([]) })).toEqual({});
  });

  it("reads the first row of a period, as a stat reads the first row of its range", () => {
    const grouped: MetricResult = {
      columns: ["bucket", "team", "n"],
      rows: [
        ["2026-11-17 00:00:00", "Atlas", 16],
        ["2026-11-17 00:00:00", "Borealis", 99],
      ],
    };

    expect(card(LAST, "P7D", { drawn: grouped })).toMatchObject({ value: 16 });
  });
});

describe("a ratio stat card", () => {
  const RATES = {
    columns: ["bucket", "rate"],
    rows: [
      ["2026-11-16 00:00:00", 50],
      ["2026-11-17 00:00:00", 10],
    ],
  };
  const ratio = (body: Partial<StatWidget>) =>
    stat({ value: "rate", compare: {}, ...body }, { percents: ["rate"] });

  it("shows the ratio the warehouse computes over the range, not a sum or a mean of its periods", () => {
    expect(
      card(ratio({}), "P7D", {
        drawn: { columns: ["rate"], rows: [[20]] },
        previous: { columns: ["rate"], rows: [[25]] },
        periods: RATES,
      })
    ).toEqual({
      value: 0.2,
      reference_value: 0.25,
      sparkline: [null, null, null, null, 50, 10],
    });
  });

  it("shows the ratio of the last period and of the period before it", () => {
    expect(
      card(ratio({ value_of: "last_period" }), "P7D", { drawn: RATES })
    ).toMatchObject({ value: 0.1, reference_value: 0.5 });
  });
});
