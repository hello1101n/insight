import type { Meta, StoryObj } from "@storybook/react-vite";

import type { ScoreDetail, ScoreList } from "@/api/scoring-client";
import {
  ScoreDetailView,
  ScoreListView,
} from "@/components/portal/scoring-view";
import i18n from "@/i18n";

void i18n.changeLanguage("en");

const MANAGER = "00000000-0000-4000-8000-000000000001";
const REPORT = "00000000-0000-4000-8000-000000000002";
const INDIRECT = "00000000-0000-4000-8000-000000000003";

const LOWER_IS_BETTER = new Set(["friction", "abandonment", "unreviewed"]);

const LIST: ScoreList = {
  run_id: "run-1",
  from: "2026-06-06",
  to: "2026-07-07",
  compare_from: "2026-05-06",
  compare_to: "2026-06-06",
  scoring_version: "1.0",
  config_version: 4,
  show_ranks: true,
  scored: 3,
  median: 58,
  pillars: [
    { id: "flow", label: "Flow", weight: 33 },
    { id: "delivery", label: "Delivery", weight: 24 },
    { id: "craft", label: "Craft & rework", weight: 24 },
    { id: "engagement", label: "Engagement", weight: 19 },
  ],
  people: [
    row(MANAGER, "Ada Example", 70, 1, 4, [22, 18, 16, 14]),
    row(REPORT, "Bea Example", 58, 2, 2, [11, 16, 16, 15]),
    row(INDIRECT, "Cio Example", 41, 3, -5, [8, 10, 12, 11]),
  ],
};

function row(
  id: string,
  name: string,
  score: number,
  rank: number,
  delta: number,
  points: number[]
): ScoreList["people"][number] {
  const ids = ["flow", "delivery", "craft", "engagement"];
  return {
    person_id: id,
    name,
    scored: true,
    score,
    band_id: score >= 70 ? "strong" : score >= 50 ? "solid" : "developing",
    band_label: score >= 70 ? "Strong" : score >= 50 ? "Solid" : "Developing",
    rank,
    delta,
    pillars: ids.map((pillar, index) => ({
      id: pillar,
      points: points[index] ?? 0,
      level: 50,
      band_id: "solid",
      band_label: "Solid",
    })),
  };
}

const DETAIL: ScoreDetail = {
  run_id: "run-1",
  from: "2026-06-06",
  to: "2026-07-07",
  compare_from: "2026-05-06",
  compare_to: "2026-06-06",
  scoring_version: "1.0",
  config_version: 4,
  show_ranks: true,
  normalization: "org_relative",
  winsor_low: 5,
  winsor_high: 95,
  scored: 3,
  median: 58,
  bands: [
    { id: "building", label: "Building", min: 0 },
    { id: "developing", label: "Developing", min: 30 },
    { id: "solid", label: "Solid", min: 50 },
    { id: "strong", label: "Strong", min: 70 },
  ],
  person: {
    person_id: REPORT,
    name: "Bea Example",
    scored: true,
    score: 58,
    band_id: "solid",
    band_label: "Solid",
    rank: 2,
    pillars: [
      pillar("flow", "Flow", 33, 11, 33, "developing", "Developing", [
        ["friction", "Review wait", "share", 0.43, 0.2],
      ]),
      pillar("delivery", "Delivery", 24, 16, 67, "solid", "Solid", [
        ["merged", "PRs merged", "PRs", 6, 4],
        ["closed", "Tasks closed", "tasks", 9, 7],
      ]),
      pillar("craft", "Craft & rework", 24, 16, 67, "solid", "Solid", [
        ["abandonment", "PR abandonment", "rate", 0.08, 0.12],
        ["unreviewed", "Merges without approval", "rate", 0.05, 0.09],
      ]),
      pillar("engagement", "Engagement", 19, 15, 79, "strong", "Strong", [
        ["reviews", "Reviews performed", "reviews", 12, 8],
        ["coverage", "Review coverage", "rate", 0.91, 0.8],
        ["comments", "Comments on others", "comments", 18, 11],
        ["commits", "Commits", "commits", 24, 16],
        ["opened", "PRs opened", "PRs", 5, 4],
      ]),
    ],
    change: {
      was: 56,
      now: 58,
      total: 2,
      from_you: -6,
      from_team: 8,
      pillars: [
        { id: "flow", was: 27, now: 11, delta: -16 },
        { id: "delivery", was: 18, now: 16, delta: -2 },
        { id: "craft", was: 7, now: 16, delta: 9 },
        { id: "engagement", was: 4, now: 15, delta: 11 },
      ],
    },
    ahead: {
      person_id: MANAGER,
      name: "Ada Example",
      rank: 1,
      gap: 12,
      pillar_id: "flow",
      pillar_label: "Flow",
      factor_id: "friction",
      factor_label: "Review wait",
      unit: "share",
      you: 0.43,
      them: 0.17,
    },
    context: [
      {
        id: "ai_leverage",
        label: "AI leverage",
        description: "Share of pull requests the coding assistant touched.",
        format: "percent",
        value: 0,
      },
    ],
  },
};

function pillar(
  id: string,
  label: string,
  weight: number,
  points: number,
  level: number,
  band: string,
  bandLabel: string,
  factors: Array<[string, string, string, number, number]>
): ScoreDetail["person"]["pillars"][number] {
  return {
    id,
    label,
    weight,
    points,
    level,
    band_id: band,
    band_label: bandLabel,
    factors: factors.map(([factorId, factorLabel, unit, raw, median]) => ({
      id: factorId,
      label: factorLabel,
      unit,
      raw,
      percentile: level,
      median,
      weight: Math.round(100 / factors.length),
      direction: LOWER_IS_BETTER.has(factorId)
        ? "lower_is_better"
        : "higher_is_better",
    })),
  };
}

const listMeta: Meta<typeof ScoreListView> = {
  title: "Portal/Scoring",
  component: ScoreListView,
  args: { list: LIST, onOpen: () => undefined },
  decorators: [
    (Story) => (
      <div style={{ width: 960, background: "white" }}>
        <Story />
      </div>
    ),
  ],
};

export default listMeta;

type ListStory = StoryObj<typeof ScoreListView>;

export const ManagerList: ListStory = {};

export const PersonScore: ListStory = {
  render: () => (
    <ScoreDetailView
      detail={DETAIL}
      pending={false}
      error={false}
      onBack={() => undefined}
    />
  ),
};
