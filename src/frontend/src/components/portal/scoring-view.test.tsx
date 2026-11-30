// @vitest-environment jsdom
vi.mock("@tanstack/react-router", async () => {
  const { portalRouterMock } = await import("@/test/portal-router");
  return portalRouterMock();
});

import { portalRouter } from "@/test/portal-router";

import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { ScoreDetail, ScoreList } from "@/api/scoring-client";
import i18n from "@/i18n";

const mocks = vi.hoisted(() => ({
  list: { data: null as ScoreList | null, isPending: false, isError: false },
  detail: {
    data: undefined as ScoreDetail | undefined,
    isPending: false,
    isError: false,
    error: null as unknown,
  },
}));

vi.mock("@/queries/scoring", () => ({
  useScoreList: () => mocks.list,
  useScoreDetail: () => mocks.detail,
}));

import { ScoringScreen } from "./scoring-view";

const MANAGER = "00000000-0000-4000-8000-000000000001";
const REPORT = "00000000-0000-4000-8000-000000000002";

function list(): ScoreList {
  return {
    run_id: "run-1",
    from: "2026-06-06",
    to: "2026-07-07",
    compare_from: "2026-05-06",
    compare_to: "2026-06-06",
    scoring_version: "1.2",
    config_version: 3,
    show_ranks: true,
    scored: 2,
    median: 50,
    pillars: [{ id: "flow", label: "Flow", weight: 100 }],
    people: [
      row(MANAGER, "Ada Manager", 70, 1, 4),
      row(REPORT, "Bea Report", 40, 2, -3),
    ],
  };
}

function row(
  id: string,
  name: string,
  score: number,
  rank: number,
  delta: number
): ScoreList["people"][number] {
  return {
    person_id: id,
    name,
    scored: true,
    score,
    band_id: score >= 50 ? "solid" : "developing",
    band_label: score >= 50 ? "Solid" : "Developing",
    rank,
    delta,
    pillars: [
      {
        id: "flow",
        points: score,
        level: score,
        band_id: "solid",
        band_label: "Solid",
      },
    ],
  };
}

function detail(): ScoreDetail {
  return {
    run_id: "run-1",
    from: "2026-06-06",
    to: "2026-07-07",
    compare_from: "2026-05-06",
    compare_to: "2026-06-06",
    scoring_version: "1.2",
    config_version: 3,
    show_ranks: true,
    normalization: "org_relative",
    winsor_low: 5,
    winsor_high: 95,
    scored: 2,
    median: 50,
    bands: [
      { id: "building", label: "Building", min: 0 },
      { id: "developing", label: "Developing", min: 30 },
      { id: "solid", label: "Solid", min: 50 },
      { id: "strong", label: "Strong", min: 70 },
    ],
    person: {
      person_id: REPORT,
      name: "Bea Report",
      scored: true,
      score: 40,
      band_id: "developing",
      band_label: "Developing",
      rank: 2,
      pillars: [
        {
          id: "flow",
          label: "Flow",
          weight: 100,
          points: 40,
          level: 40,
          band_id: "developing",
          band_label: "Developing",
          factors: [
            {
              id: "friction",
              label: "Review wait",
              unit: "share",
              raw: 0.43,
              percentile: 40,
              median: 0.2,
              weight: 100,
              direction: "lower_is_better",
            },
          ],
        },
      ],
      change: {
        was: 42,
        now: 40,
        total: -2,
        from_you: -6,
        from_team: 4,
        pillars: [{ id: "flow", was: 42, now: 40, delta: -2 }],
      },
      ahead: {
        person_id: MANAGER,
        name: "Ada Manager",
        rank: 1,
        gap: 30,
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
          description: "Share of assisted pull requests.",
          format: "percent",
          value: 0,
        },
      ],
    },
  };
}

describe("ScoringScreen", () => {
  beforeEach(async () => {
    portalRouter.reset("/people/manager/team/score");
    mocks.list = { data: list(), isPending: false, isError: false };
    mocks.detail = {
      data: undefined,
      isPending: false,
      isError: false,
      error: null,
    };
    await i18n.changeLanguage("en");
  });

  it("lists the people identity returned and opens one score", async () => {
    const user = userEvent.setup();
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.getByText("Ada Manager")).toBeInTheDocument();
    expect(screen.getByText("Bea Report")).toBeInTheDocument();
    expect(screen.queryByText("Cyd Stranger")).not.toBeInTheDocument();

    await user.click(screen.getByText("Bea Report"));
    expect(portalRouter.search.focus).toBe(REPORT);
  });

  it("shows the person score, the split, and the unscored context", () => {
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.getAllByText("40").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Developing").length).toBeGreaterThan(0);
    expect(screen.getByText("-6")).toBeInTheDocument();
    expect(screen.getByText("+4")).toBeInTheDocument();
    expect(screen.getByText(/40 = 40/)).toBeInTheDocument();
    expect(screen.getByText(/AI leverage/)).toBeInTheDocument();
    expect(screen.getByText(/context, not scored/)).toBeInTheDocument();
  });

  it("does not reveal a hidden neighbor's score or rank", () => {
    portalRouter.set({ focus: REPORT });
    const hidden = detail();
    hidden.person.ahead = {
      person_id: "",
      name: "the next person",
      rank: null,
      gap: null,
      pillar_id: "flow",
      pillar_label: "Flow",
      factor_id: null,
      factor_label: null,
      unit: null,
      you: null,
      them: null,
    };
    mocks.detail = {
      data: hidden,
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    expect(
      screen.getByText(/The next person is ahead, mostly Flow/)
    ).toBeInTheDocument();
    expect(screen.queryByText(/by \d+ pts/)).not.toBeInTheDocument();
  });

  it("does not call a scored person unscored when the run has no comparison", () => {
    portalRouter.set({ focus: REPORT });
    const scored = detail();
    scored.person.change = null;
    mocks.detail = {
      data: scored,
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.getByText("Bea Report")).toBeInTheDocument();
    expect(screen.queryByText(/Not enough activity/)).not.toBeInTheDocument();
  });

  it("labels the period like the period bar", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 6, 10));
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.getByText("6 Jun – 6 Jul")).toBeInTheDocument();
    vi.useRealTimers();
  });

  it("labels the comparison window like the period bar", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 6, 10));
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.getByText("6 May – 5 Jun")).toBeInTheDocument();
    vi.useRealTimers();
  });

  it("shows no Experimental badge on a person's score", () => {
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.queryByText("Experimental")).not.toBeInTheDocument();
  });

  it("explains the team part of the change", async () => {
    const user = userEvent.setup();
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    await user.click(
      screen.getByRole("button", { name: "About From the team" })
    );

    expect(
      await screen.findByText(/because the other people's numbers changed/)
    ).toBeInTheDocument();
  });

  it("explains the person's own part of the change", async () => {
    const user = userEvent.setup();
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    await user.click(
      screen.getByRole("button", { name: "About From Bea Report" })
    );

    expect(
      await screen.findByText(/because Bea Report's own numbers changed/)
    ).toBeInTheDocument();
  });

  it("adds no line under the first-ranked person's score", () => {
    portalRouter.set({ focus: REPORT });
    const first = detail();
    first.person.rank = 1;
    first.person.ahead = null;
    mocks.detail = {
      data: first,
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.queryByText(/First of/)).not.toBeInTheDocument();
  });

  it("shows the scoring version next to the title", () => {
    render(<ScoringScreen person={MANAGER} />);

    expect(
      screen.getByRole("heading", { name: "Scoring 1.2" })
    ).toBeInTheDocument();
  });

  it("shows the scoring version on a person's score", () => {
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.getByText("Scoring 1.2")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Scoring 1.2" })
    ).not.toBeInTheDocument();
  });

  it("keeps the calculation closed at the end of the page until it is opened", () => {
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    const toggle = screen.getByRole("button", {
      name: "How it was calculated",
    });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText("Score: 40 = 40")).not.toBeInTheDocument();
  });

  it("opens the formula with the person's numbers", async () => {
    const user = userEvent.setup();
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    await user.click(
      screen.getByRole("button", { name: "How it was calculated" })
    );

    expect(
      screen.getByRole("button", { name: "How it was calculated" })
    ).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("Score: 40 = 40")).toBeInTheDocument();
    expect(
      screen.getByText("Flow: 100% × level 40 ≈ 40 pts")
    ).toBeInTheDocument();
    expect(
      screen.getByText("Level 40 = 100% × Review wait 40")
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Review wait: 0.43 share, lower is better → percentile 40"
      )
    ).toBeInTheDocument();
    expect(screen.getByText(/Values below P5 count as P5/)).toBeInTheDocument();
  });

  it("names the config version in the formula", async () => {
    const user = userEvent.setup();
    portalRouter.set({ focus: REPORT });
    mocks.detail = {
      data: detail(),
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    await user.click(
      screen.getByRole("button", { name: "How it was calculated" })
    );

    expect(
      await screen.findByText("Scoring 1.2 · config v3")
    ).toBeInTheDocument();
  });

  it("names the built-in default when the run used no saved config", async () => {
    const user = userEvent.setup();
    portalRouter.set({ focus: REPORT });
    const builtin = detail();
    builtin.config_version = null;
    mocks.detail = {
      data: builtin,
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    await user.click(
      screen.getByRole("button", { name: "How it was calculated" })
    );

    expect(
      await screen.findByText("Scoring 1.2 · built-in default")
    ).toBeInTheDocument();
  });

  it("shares a pillar's weight among the factors that have a value", async () => {
    const user = userEvent.setup();
    portalRouter.set({ focus: REPORT });
    const partial = detail();
    partial.person.pillars[0].factors = [
      { ...partial.person.pillars[0].factors[0], weight: 30 },
      {
        id: "pickup",
        label: "Pickup time",
        unit: "d",
        raw: 2,
        percentile: 60,
        median: 3,
        weight: 20,
        direction: "lower_is_better",
      },
    ];
    mocks.detail = {
      data: partial,
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    await user.click(
      screen.getByRole("button", { name: "How it was calculated" })
    );

    expect(
      await screen.findByText(
        "Level 40 = 60% × Review wait 40 + 40% × Pickup time 60"
      )
    ).toBeInTheDocument();
  });

  it("shows the version and no person lines for a person who is not scored", async () => {
    const user = userEvent.setup();
    portalRouter.set({ focus: REPORT });
    const unscored = detail();
    unscored.person.scored = false;
    unscored.person.score = null;
    unscored.person.pillars = [];
    unscored.person.change = null;
    mocks.detail = {
      data: unscored,
      isPending: false,
      isError: false,
      error: null,
    };
    render(<ScoringScreen person={MANAGER} />);

    expect(screen.getByText("Scoring 1.2")).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "How it was calculated" })
    );

    expect(screen.queryByText(/^Score:/)).not.toBeInTheDocument();
    expect(screen.getByText(/A percentile is the share/)).toBeInTheDocument();
  });

  it("says when a score has not been published", () => {
    mocks.list = { data: null, isPending: false, isError: false };
    render(<ScoringScreen person={MANAGER} />);
    expect(screen.getByText(/No score yet/)).toBeInTheDocument();
  });
});
