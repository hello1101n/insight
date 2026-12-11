// @vitest-environment jsdom
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import type { PersonSearchResponse, PersonSummary } from "@/api/identity-client";
import type { DecideAccounts } from "@/lib/identities/use-decide";

interface Listing {
  data: { pages: PersonSearchResponse[] } | undefined;
  isLoading: boolean;
  isError: boolean;
  isSuccess: boolean;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: ReturnType<typeof vi.fn>;
  refetch: ReturnType<typeof vi.fn>;
}

const store = vi.hoisted(() => ({
  roster: undefined as unknown as Listing,
  lookup: undefined as unknown as Listing,
  asked: [] as Array<{ q: string; intent: string; source: string }>,
  decide: vi.fn(),
  layout: "wide",
}));

vi.mock("@tanstack/react-router", async () => {
  const { portalRouterMock } = await import("@/test/portal-router");
  return portalRouterMock();
});
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count, getItemKey }: { count: number; getItemKey: (i: number) => string }) => ({
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({ index, key: getItemKey(index), start: index * 60 })),
    getTotalSize: () => count * 60,
    measureElement: vi.fn(),
    scrollToIndex: vi.fn(),
  }),
}));
vi.mock("@/hooks/use-debounced-value", () => ({
  useDebouncedValue: <T,>(value: T) => value,
}));
vi.mock("@/lib/portal/use-shell-layout", () => ({ useShellLayout: () => store.layout }));
vi.mock("@/lib/identities/use-decide", () => ({
  useDecide: () => ({ decide: store.decide, running: false }),
}));
vi.mock("@/queries/identity-resolution", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/queries/identity-resolution")>()),
  usePersonList: (q: string, intent: string, source: string) => {
    store.asked.push({ q, intent, source });
    return source === "roster" ? store.roster : store.lookup;
  },
}));
vi.mock("@/components/portal/identities/person-panel", () => ({
  PersonPanel: ({
    person,
    showTitle,
    onDecide,
    onMerged,
  }: {
    person: PersonSummary;
    showTitle: boolean;
    onDecide: DecideAccounts;
    onMerged: (kept: PersonSummary) => void;
  }) => (
    <div>
      {showTitle ? <h2>{person.display_name}</h2> : null}
      <button
        type="button"
        onClick={() =>
          void onDecide([{ source: "github", source_id: "s1", account_id: "x" }], {
            kind: "not_a_person",
          })
        }
      >
        Decide
      </button>
      <button type="button" onClick={() => onMerged(FAR)}>
        Merge into Far
      </button>
    </div>
  ),
}));

import { portalRouter } from "@/test/portal-router";
import { scrollEndIntoView } from "@/test/intersection-observer";

import { PeopleScope } from "./people-scope";

const ANN: PersonSummary = {
  person_id: "01900000-0000-7000-8000-0000000000a0",
  display_name: "Ann Lee",
  job_title: "Designer",
  email: "ann@example.com",
};
const BOB: PersonSummary = {
  person_id: "01900000-0000-7000-8000-0000000000b0",
  display_name: "Bob Park",
};
const FAR: PersonSummary = {
  person_id: "01900000-0000-7000-8000-0000000000f0",
  display_name: "Far Away",
};

function listing(pages: PersonSearchResponse[] | undefined, over: Partial<Listing> = {}): Listing {
  return {
    data: pages ? { pages } : undefined,
    isLoading: false,
    isError: false,
    isSuccess: pages !== undefined,
    hasNextPage: false,
    isFetchingNextPage: false,
    fetchNextPage: vi.fn(),
    refetch: vi.fn(),
    ...over,
  };
}

const row = (name: RegExp) => screen.getByRole("button", { name });
const panel = () => screen.getByRole("heading", { level: 2 });

beforeEach(() => {
  portalRouter.reset("/manage/identities/people");
  store.layout = "wide";
  store.asked = [];
  store.roster = listing([{ items: [ANN, BOB] }]);
  store.lookup = listing(undefined);
  store.decide.mockReset().mockResolvedValue({ outcome: { applied: 1, already_decided: 0, items: [] }, failure: null });
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((step) => {
    step(0);
    return 0;
  });
});

describe("PeopleScope", () => {
  it("lists the roster with name, job title and email, and no person id", () => {
    render(<PeopleScope query="" />);

    const people = within(screen.getByRole("region", { name: "People" }));
    expect(people.getAllByRole("button").map((each) => each.textContent)).toEqual([
      "ALAnn LeeDesigner · ann@example.com",
      "BPBob Park",
    ]);
    expect(store.asked).toContainEqual({ q: "", intent: "browse", source: "roster" });
    expect(screen.getByRole("region", { name: "People" })).not.toHaveTextContent(ANN.person_id);
  });

  it("searches the roster with the search text", () => {
    render(<PeopleScope query="bob" />);

    expect(store.asked).toContainEqual({ q: "bob", intent: "browse", source: "roster" });
  });

  it("opens the first person on load and the person a click selects", async () => {
    render(<PeopleScope query="" />);
    expect(panel()).toHaveTextContent("Ann Lee");

    await userEvent.click(row(/Bob Park/));

    expect(panel()).toHaveTextContent("Bob Park");
    expect(portalRouter.search.person).toBe(BOB.person_id);
  });

  it("moves the selection with the arrow keys", async () => {
    render(<PeopleScope query="" />);

    row(/Ann Lee/).focus();
    await userEvent.keyboard("{ArrowDown}");

    expect(portalRouter.search.person).toBe(BOB.person_id);
    expect(row(/Bob Park/)).toHaveFocus();
  });

  it("opens a linked person whatever the case of the id", () => {
    portalRouter.set({ person: BOB.person_id.toUpperCase() });
    render(<PeopleScope query="" />);

    expect(panel()).toHaveTextContent("Bob Park");
  });

  it("finds a linked person who is not on the roster list", () => {
    store.lookup = listing([{ items: [FAR] }]);
    portalRouter.set({ person: FAR.person_id });
    render(<PeopleScope query="" />);

    expect(store.asked).toContainEqual({ q: FAR.person_id, intent: "match", source: "identities" });
    expect(panel()).toHaveTextContent("Far Away");
  });

  it("says when a linked person is not found", () => {
    store.lookup = listing([{ items: [] }]);
    portalRouter.set({ person: FAR.person_id });
    render(<PeopleScope query="" />);

    expect(screen.getByText("This person was not found. The link may be old.")).toBeInTheDocument();
  });

  it("opens the person a merge kept", async () => {
    render(<PeopleScope query="" />);

    await userEvent.click(screen.getByRole("button", { name: "Merge into Far" }));

    expect(portalRouter.search.person).toBe(FAR.person_id);
  });

  it("puts focus back on the person row after a decision", async () => {
    render(<PeopleScope query="" />);

    await userEvent.click(screen.getByRole("button", { name: "Decide" }));

    expect(store.decide).toHaveBeenCalledOnce();
    await waitFor(() => expect(row(/Ann Lee/)).toHaveFocus());
  });

  it("reads the next page when the end of the list comes into view", () => {
    store.roster = listing([{ items: [ANN] }], { hasNextPage: true });
    render(<PeopleScope query="" />);

    scrollEndIntoView();

    expect(store.roster.fetchNextPage).toHaveBeenCalledOnce();
  });

  it.each([
    ["", "No people to show yet."],
    ["zzz", "No person matches the search."],
  ])("says why the list is empty for the search %j", (query, message) => {
    store.roster = listing([{ items: [] }]);
    render(<PeopleScope query={query} />);

    expect(screen.getByText(message)).toBeInTheDocument();
  });

  it("offers a retry when the roster does not load", async () => {
    store.roster = listing(undefined, { isError: true });
    render(<PeopleScope query="" />);

    await userEvent.click(screen.getByRole("button", { name: /retry/i }));

    expect(store.roster.refetch).toHaveBeenCalledOnce();
  });

  it("opens the person in a dialog on a narrow screen", async () => {
    store.layout = "narrow";
    render(<PeopleScope query="" />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await userEvent.click(row(/Bob Park/));

    expect(within(screen.getByRole("dialog")).getByRole("heading")).toHaveTextContent("Bob Park");
  });
});
