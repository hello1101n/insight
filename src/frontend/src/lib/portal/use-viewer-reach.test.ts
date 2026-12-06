import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { PeopleListItem } from "@/api/identity-client";

const mocks = vi.hoisted(() => ({
  roster: [] as PeopleListItem[],
  isFlat: false,
  policyPending: false,
  rosterPending: false,
}));

vi.mock("@/auth", () => ({ useViewer: () => ({ personId: "me" }) }));
vi.mock("@/queries/visible-roster", () => ({
  useVisibleRoster: () => ({
    roster: mocks.roster,
    isPending: mocks.rosterPending,
    isError: false,
  }),
}));
vi.mock("@/queries/identity-me", () => ({
  useVisibilityPolicy: () => ({
    policy: mocks.isFlat ? "flat" : "org_chart",
    isFlat: mocks.isFlat,
    isPending: mocks.policyPending,
  }),
}));

import { useViewerReach, viewerSeesOthers, type ViewerReach } from "./use-viewer-reach";

function person(id: string, managerPersonId: string | null = null): PeopleListItem {
  return {
    person_id: id,
    email: `${id}@example.com`,
    display_name: id,
    first_name: null,
    last_name: null,
    username: null,
    attributes: {},
    manager_person_id: managerPersonId,
    manager_name: null,
  };
}

describe("useViewerReach", () => {
  it("opens the org zones for a lead on a hierarchical install", () => {
    mocks.roster = [person("me"), person("report", "me")];
    mocks.isFlat = false;
    mocks.policyPending = false;
    mocks.rosterPending = false;

    const { result } = renderHook(() => useViewerReach());

    expect(result.current.canSeeOthers).toBe(true);
    expect(result.current.isManager).toBe(true);
  });

  it("keeps them shut for a leaf IC on a hierarchical install", () => {
    mocks.roster = [person("me")];
    mocks.isFlat = false;

    const { result } = renderHook(() => useViewerReach());

    expect(result.current.canSeeOthers).toBe(false);
    expect(result.current.isManager).toBe(false);
  });

  it("opens them under a flat policy even with nobody to manage", () => {
    mocks.roster = [person("me")];
    mocks.isFlat = true;

    const { result } = renderHook(() => useViewerReach());

    expect(result.current.canSeeOthers).toBe(true);
    expect(result.current.isManager).toBe(false);
  });

  it("keeps them closed for a viewer with no reports who is shown other people", () => {
    mocks.roster = [person("me"), person("ada"), person("grace", "ada")];
    mocks.isFlat = false;
    mocks.rosterPending = false;
    mocks.policyPending = false;

    const { result } = renderHook(() => useViewerReach());

    expect(result.current.canSeeOthers).toBe(false);
  });

  it.each<[string, ViewerReach, boolean]>([
    [
      "a resolved viewer who can see other people",
      { canSeeOthers: true, isManager: true, isPending: false, isError: false },
      true,
    ],
    [
      "a resolved viewer who cannot see other people",
      { canSeeOthers: false, isManager: false, isPending: false, isError: false },
      false,
    ],
    [
      "a pending answer, even when the last value can see other people",
      { canSeeOthers: true, isManager: true, isPending: true, isError: false },
      false,
    ],
    [
      "an errored answer",
      { canSeeOthers: false, isManager: false, isPending: true, isError: true },
      false,
    ],
  ])("sees others: %s", (_case, reach, expected) => {
    expect(viewerSeesOthers(reach), `case: ${_case}`).toBe(expected);
  });

  it("waits rather than deciding while either answer is in flight", () => {
    mocks.roster = [];
    mocks.isFlat = false;
    mocks.rosterPending = true;
    mocks.policyPending = true;

    const { result } = renderHook(() => useViewerReach());

    expect(result.current.isPending).toBe(true);
  });
});
