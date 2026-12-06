// @vitest-environment jsdom
import { act, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.hoisted(() => {
  window.__INSIGHT_CONFIG__ = { nav: { planned: [] } };
});

vi.mock("@/components/portal/employees-view", () => ({ EmployeesView: () => null }));
vi.mock("@/components/portal/metrics-view", () => ({ MetricsView: () => null }));
vi.mock("@/components/portal/scoring-view", () => ({
  ScoringScreen: () => <div data-testid="scoring" />,
}));
vi.mock("@/components/portal/team-state-view", () => ({
  TeamStateView: () => <div data-testid="team" />,
}));
vi.mock("@/lib/portal/portal-nav", () => ({
  usePortalNavActions: () => ({ replaceScope: vi.fn() }),
}));
vi.mock("@/lib/portal/route-scope-sync", () => ({ claimScopeSync: () => false }));

import { setPortalShowPlanned } from "@/lib/portal/portal-store";

import { PeopleView } from "./people-view";

beforeEach(() => {
  act(() => setPortalShowPlanned(false));
});

describe("PeopleView · Work profiles", () => {
  it("opens Work profiles while planned sections are off", () => {
    render(<PeopleView person="p-1" item="scoring" />);

    expect(screen.getByTestId("scoring")).toBeInTheDocument();
    expect(screen.queryByTestId("team")).toBeNull();
  });
});
