// @vitest-environment jsdom
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import type {
  AccountMatch,
  AccountSearchResponse,
  PersonSearchResponse,
  PersonSummary,
} from "@/api/identity-client";
import type { DecideAccounts } from "@/lib/identities/use-decide";
import { accountKey } from "@/lib/identities/account-key";

interface Listing<Page> {
  data: { pages: Page[] } | undefined;
  isPending: boolean;
  isLoading: boolean;
  isError: boolean;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: ReturnType<typeof vi.fn>;
  refetch: ReturnType<typeof vi.fn>;
}

const store = vi.hoisted(() => ({
  roster: undefined as unknown as Listing<PersonSearchResponse>,
  personLookup: undefined as unknown as Listing<PersonSearchResponse>,
  accounts: undefined as unknown as Listing<AccountSearchResponse>,
  accountLookup: undefined as unknown as Listing<AccountSearchResponse>,
  asked: [] as Array<{ list: string; q: string; intent: string; scope: string }>,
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
    store.asked.push({ list: "people", q, intent, scope: source });
    return source === "roster" ? store.roster : store.personLookup;
  },
  useAccountList: (q: string, intent: string, sources: readonly string[]) => {
    store.asked.push({ list: "accounts", q, intent, scope: sources.join(",") });
    return intent === "browse" ? store.accounts : store.accountLookup;
  },
}));
vi.mock("@/components/portal/identities/account-panel", () => ({
  AccountPanel: ({
    account,
    showTitle,
    onDecide,
  }: {
    account: AccountMatch;
    showTitle: boolean;
    onDecide: DecideAccounts;
  }) => (
    <div>
      {showTitle ? <h2>{account.email ?? account.account_id}</h2> : null}
      <button type="button" onClick={() => void onDecide([account], { kind: "not_a_person" })}>
        Decide
      </button>
    </div>
  ),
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

import { FindScope } from "./find-scope";

let made = 0;
function person(name: string, over: Partial<PersonSummary> = {}): PersonSummary {
  made += 1;
  const person_id = `01900000-0000-7000-8000-${String(made).padStart(10, "0")}ab`;
  return { person_id, display_name: name, ...over };
}

const ANN = person("Ann Lee", { job_title: "Designer", email: "ann@example.com" });
const BOB = person("Bob Park");
const FAR = person("Far Away");

function match(over: Partial<AccountMatch>): AccountMatch {
  return {
    source: "github",
    source_id: "s1",
    account_id: "dev-1",
    email: null,
    username: null,
    display_name: null,
    person: null,
    excluded: false,
    bound_by_operator: false,
    ...over,
  };
}

const ANN_GH = match({ account_id: "ann-gh", email: "ann@example.com", person: BOB });
const BOT = match({ account_id: "ci-bot", source: "gitlab", excluded: true });
const CY = match({ account_id: "cy", email: "cy@example.com" });

function listing<Page>(pages: Page[] | undefined, over: Partial<Listing<Page>> = {}): Listing<Page> {
  return {
    data: pages ? { pages } : undefined,
    isPending: pages === undefined && !over.isError,
    isLoading: false,
    isError: false,
    hasNextPage: false,
    isFetchingNextPage: false,
    fetchNextPage: vi.fn(),
    refetch: vi.fn(),
    ...over,
  };
}

const list = () => within(screen.getByRole("region", { name: "People and accounts" }));
const headers = () => list().queryAllByText(/^(People|Accounts)$/).map((each) => each.textContent);
const row = (name: RegExp) => screen.getByRole("button", { name });
const rowNames = () => list().getAllByRole("button").map((each) => each.textContent);
const panel = () => screen.getByRole("heading", { level: 2 });

function renderScope(query = "", sources: readonly string[] = []) {
  return render(<FindScope query={query} sources={sources} />);
}

beforeEach(() => {
  portalRouter.reset("/manage/identities/find");
  store.layout = "wide";
  store.asked = [];
  store.roster = listing([{ items: [ANN, BOB] }]);
  store.personLookup = listing(undefined);
  store.accounts = listing([{ items: [ANN_GH, BOT, CY] }]);
  store.accountLookup = listing(undefined);
  store.decide.mockReset().mockResolvedValue({ outcome: { applied: 1, already_decided: 0, items: [] }, failure: null });
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((step) => {
    step(0);
    return 0;
  });
});

describe("FindScope", () => {
  it("lists the people first, then the accounts, each under its header", () => {
    renderScope();

    expect(headers()).toEqual(["People", "Accounts"]);
    expect(rowNames()).toEqual([
      "ALAnn LeeDesigner · ann@example.com",
      "BPBob Park",
      "ann@example.comgithub · ann-ghBob Park",
      "ci-botgitlab · ci-botNot a person",
      "cy@example.comgithub · cyNo person",
    ]);
    expect(list().queryByText(ANN.person_id)).not.toBeInTheDocument();
  });

  it("searches the roster with the text and the accounts with the text and the sources", () => {
    renderScope("ann", ["github"]);

    expect(store.asked).toContainEqual({ list: "people", q: "ann", intent: "browse", scope: "roster" });
    expect(store.asked).toContainEqual({ list: "accounts", q: "ann", intent: "browse", scope: "github" });
  });

  it("shows five people, then the rest of the page, then the next page", async () => {
    const seven = ["Al", "Bo", "Cy", "Di", "Ed", "Fy", "Gu"].map((name) => person(name));
    store.roster = listing([{ items: seven }], { hasNextPage: true });
    renderScope();
    expect(list().queryByRole("button", { name: /Fy/ })).not.toBeInTheDocument();

    await userEvent.click(row(/^Show more people$/));
    expect(row(/Gu/)).toBeInTheDocument();
    expect(store.roster.fetchNextPage).not.toHaveBeenCalled();

    await userEvent.click(row(/^Show more people$/));
    expect(store.roster.fetchNextPage).toHaveBeenCalledOnce();
  });

  it("moves the focus to the first person it reveals", async () => {
    const seven = ["Al", "Bo", "Cy", "Di", "Ed", "Fy", "Gu"].map((name) => person(name));
    store.roster = listing([{ items: seven }]);
    renderScope();

    await userEvent.click(row(/^Show more people$/));

    expect(row(/^Fy/)).toHaveFocus();
    expect(screen.queryByRole("button", { name: "Show more people" })).not.toBeInTheDocument();
  });

  it("offers no more people when every person is shown", () => {
    renderScope();

    expect(screen.queryByRole("button", { name: "Show more people" })).not.toBeInTheDocument();
  });

  it("drops the header of a section with no result", () => {
    store.roster = listing([{ items: [] }]);
    const view = renderScope("ci-bot");
    expect(headers()).toEqual(["Accounts"]);

    store.roster = listing([{ items: [ANN] }]);
    store.accounts = listing([{ items: [] }]);
    view.rerender(<FindScope query="ann" sources={[]} />);
    expect(headers()).toEqual(["People"]);
  });

  it.each([
    ["", "No people or accounts to show yet."],
    ["zzz", "No people or accounts match."],
  ])("says once that nothing matches the search %j", (query, message) => {
    store.roster = listing([{ items: [] }]);
    store.accounts = listing([{ items: [] }]);
    renderScope(query);

    expect(screen.getByText(message)).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "People and accounts" })).not.toBeInTheDocument();
  });

  it("opens the first person on load", () => {
    renderScope();

    expect(panel()).toHaveTextContent("Ann Lee");
    expect(row(/^Ann Lee/)).toHaveAttribute("aria-current", "true");
  });

  it("opens the first account on load when no person matches", () => {
    store.roster = listing([{ items: [] }]);
    renderScope("ann");

    expect(panel()).toHaveTextContent("ann@example.com");
  });

  it("links one item at a time: a person or an account", async () => {
    renderScope();

    await userEvent.click(row(/^cy@example\.com/));
    expect(panel()).toHaveTextContent("cy@example.com");
    expect(portalRouter.search).toEqual({ acct: accountKey(CY) });
    expect(portalRouter.navigations.at(-1)).toMatchObject({ replace: true });

    await userEvent.click(row(/^Bob Park/));
    expect(panel()).toHaveTextContent("Bob Park");
    expect(portalRouter.search).toEqual({ person: BOB.person_id });
  });

  it("moves across both sections with the arrow keys and sends Enter to the panel", async () => {
    renderScope();

    row(/^Bob Park/).focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(portalRouter.search).toEqual({ acct: accountKey(ANN_GH) });
    expect(row(/^ann@example\.com/)).toHaveFocus();

    await userEvent.keyboard("{ArrowUp}");
    expect(portalRouter.search).toEqual({ person: BOB.person_id });
    expect(row(/^Bob Park/)).toHaveFocus();

    await userEvent.keyboard("{Enter}");
    expect(screen.getByRole("button", { name: "Decide" })).toHaveFocus();

    await userEvent.keyboard("{Escape}");
    expect(row(/^Bob Park/)).toHaveFocus();
  });

  it.each<[string, Partial<{ acct: string; person: string }>, RegExp]>([
    ["account", { acct: accountKey(CY) }, /^cy@example\.com/],
    ["person", { person: BOB.person_id }, /^Bob Park/],
  ])("keeps the decided %s open and puts focus back on its row", async (_kind, linked, name) => {
    portalRouter.set(linked);
    renderScope();

    await userEvent.click(screen.getByRole("button", { name: "Decide" }));

    expect(store.decide).toHaveBeenCalledOnce();
    await waitFor(() => expect(row(name)).toHaveFocus());
  });

  it("opens the person a merge kept", async () => {
    renderScope();

    await userEvent.click(screen.getByRole("button", { name: "Merge into Far" }));

    expect(portalRouter.search).toEqual({ person: FAR.person_id });
  });

  it("says once, above the accounts, when the server held back the suggestions of a page", () => {
    store.accounts = listing([{ items: [ANN_GH] }, { items: [CY], address_holders_withheld: true }]);
    renderScope();

    const line = screen.getAllByText("Suggestions are not available for these results.");
    expect(line).toHaveLength(1);
    expect(list().getByText("Accounts").compareDocumentPosition(line[0]!)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(line[0]!.compareDocumentPosition(row(/^ann@example\.com/))).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it("adds no such line when every page has its suggestions", () => {
    renderScope();

    expect(screen.queryByText("Suggestions are not available for these results.")).not.toBeInTheDocument();
  });

  it("reads the next page of accounts when the end of the list comes into view", () => {
    store.accounts = listing([{ items: [ANN_GH] }], { hasNextPage: true });
    renderScope();

    scrollEndIntoView();

    expect(store.accounts.fetchNextPage).toHaveBeenCalledOnce();
  });

  it("opens a linked person whatever the case of the id", () => {
    portalRouter.set({ person: BOB.person_id.toUpperCase() });
    renderScope();

    expect(panel()).toHaveTextContent("Bob Park");
  });

  it("finds a linked person who is not in the list", () => {
    store.personLookup = listing([{ items: [FAR] }]);
    portalRouter.set({ person: FAR.person_id });
    renderScope();

    expect(store.asked).toContainEqual({ list: "people", q: FAR.person_id, intent: "match", scope: "identities" });
    expect(panel()).toHaveTextContent("Far Away");
  });

  it("finds a linked person when the roster does not load", () => {
    store.roster = listing(undefined, { isError: true });
    store.personLookup = listing([{ items: [FAR] }]);
    portalRouter.set({ person: FAR.person_id });
    renderScope();

    expect(panel()).toHaveTextContent("Far Away");
  });

  it("finds a linked account that the list does not hold", () => {
    const far = match({ account_id: "far-1", source: "gitlab", email: "far@example.com" });
    store.accountLookup = listing([{ items: [match({ account_id: "far-10", source: "gitlab" }), far] }]);
    portalRouter.set({ acct: accountKey(far) });
    renderScope();

    expect(store.asked).toContainEqual({ list: "accounts", q: "far-1", intent: "match", scope: "gitlab" });
    expect(panel()).toHaveTextContent("far@example.com");
  });

  it.each<[string, Partial<{ acct: string; person: string }>, string]>([
    ["person", { person: FAR.person_id }, "This person was not found. The link may be old."],
    ["account", { acct: "gitlab:s1:gone" }, "This account was not found. The link may be old."],
  ])("says when a linked %s is not found", (_kind, linked, message) => {
    store.personLookup = listing([{ items: [] }]);
    store.accountLookup = listing([{ items: [] }]);
    portalRouter.set(linked);
    renderScope();

    expect(screen.getByText(message)).toBeInTheDocument();
  });

  it.each<[string, () => { refetch: ReturnType<typeof vi.fn> }, string, RegExp]>([
    [
      "people",
      () => (store.roster = listing(undefined, { isError: true })),
      "The list of people did not load.",
      /^cy@example\.com/,
    ],
    [
      "accounts",
      () => (store.accounts = listing(undefined, { isError: true })),
      "Account search failed. Try again.",
      /^Ann Lee/,
    ],
  ])("keeps the other section and offers a retry when the %s do not load", async (_list, fail, message, kept) => {
    const failing = fail();
    renderScope();

    expect(screen.getByRole("status", { name: message })).toBeInTheDocument();
    expect(row(kept)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /retry/i }));

    expect(failing.refetch).toHaveBeenCalledOnce();
  });

  describe("on a narrow screen", () => {
    beforeEach(() => {
      store.layout = "narrow";
    });

    it.each([
      [/^cy@example\.com/, "cy@example.com"],
      [/^Bob Park/, "Bob Park"],
    ])("shows the list alone until a row is opened", async (name, title) => {
      renderScope();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

      await userEvent.click(row(name));

      expect(within(screen.getByRole("dialog")).getByRole("heading")).toHaveTextContent(title);
    });

    it("moves the focus across sections with the arrow keys and opens a row only on Enter", async () => {
      renderScope();

      row(/^Bob Park/).focus();
      await userEvent.keyboard("{ArrowDown}");
      expect(row(/^ann@example\.com/)).toHaveFocus();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(portalRouter.search).toEqual({});

      await userEvent.keyboard("{Enter}");
      expect(within(screen.getByRole("dialog")).getByRole("heading")).toHaveTextContent("ann@example.com");
    });

    it("closes the item and clears it from the link", async () => {
      portalRouter.set({ acct: accountKey(CY) });
      renderScope();

      await userEvent.keyboard("{Escape}");

      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(portalRouter.search).toEqual({});
    });
  });
});
