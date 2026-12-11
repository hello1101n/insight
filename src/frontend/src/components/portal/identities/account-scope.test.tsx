// @vitest-environment jsdom
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import type { AccountMatch, AccountSearchResponse, PersonSummary } from "@/api/identity-client";
import type { DecideAccounts } from "@/lib/identities/use-decide";
import { accountKey } from "@/lib/identities/account-key";

interface Listing {
  data: { pages: AccountSearchResponse[] } | undefined;
  isLoading: boolean;
  isError: boolean;
  isSuccess: boolean;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: ReturnType<typeof vi.fn>;
  refetch: ReturnType<typeof vi.fn>;
}

const store = vi.hoisted(() => ({
  list: undefined as unknown as Listing,
  lookup: undefined as unknown as Listing,
  asked: [] as Array<{ q: string; intent: string; sources: readonly string[] }>,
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
  useAccountList: (q: string, intent: string, sources: readonly string[]) => {
    store.asked.push({ q, intent, sources });
    return intent === "browse" ? store.list : store.lookup;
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

import { portalRouter } from "@/test/portal-router";
import { scrollEndIntoView } from "@/test/intersection-observer";

import { AccountScope } from "./account-scope";

const BOB: PersonSummary = {
  person_id: "01900000-0000-7000-8000-0000000000b0",
  display_name: "Bob Park",
};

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

const ANN = match({ account_id: "ann-gh", email: "ann@example.com", person: BOB });
const BOT = match({ account_id: "ci-bot", source: "gitlab", excluded: true });
const CY = match({ account_id: "cy", email: "cy@example.com" });

function listing(pages: AccountSearchResponse[] | undefined, over: Partial<Listing> = {}): Listing {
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

function renderScope(query = "", sources: readonly string[] = []) {
  return render(<AccountScope query={query} sources={sources} />);
}

beforeEach(() => {
  portalRouter.reset("/manage/identities/accounts");
  store.layout = "wide";
  store.asked = [];
  store.list = listing([{ items: [ANN, BOT, CY] }]);
  store.lookup = listing(undefined);
  store.decide.mockReset().mockResolvedValue({ outcome: { applied: 1, already_decided: 0, items: [] }, failure: null });
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((step) => {
    step(0);
    return 0;
  });
});

describe("AccountScope", () => {
  it("lists each account with its source, id and who has it", () => {
    renderScope();

    const accounts = within(screen.getByRole("region", { name: "Accounts" }));
    expect(accounts.getAllByRole("button").map((each) => each.textContent)).toEqual([
      "ann@example.comgithub · ann-ghBob Park",
      "ci-botgitlab · ci-botNot a person",
      "cy@example.comgithub · cyNo person",
    ]);
  });

  it("searches the server with the search text and the picked sources", () => {
    renderScope("ann", ["github"]);

    expect(store.asked).toContainEqual({ q: "ann", intent: "browse", sources: ["github"] });
  });

  it("opens the first account on load and the account a click selects", async () => {
    renderScope();
    expect(panel()).toHaveTextContent("ann@example.com");

    await userEvent.click(row(/^cy@example\.com/));

    expect(panel()).toHaveTextContent("cy@example.com");
    expect(portalRouter.search.acct).toBe(accountKey(CY));
    expect(portalRouter.navigations.at(-1)).toMatchObject({ replace: true });
  });

  it("moves the selection with the arrow keys and sends Enter to the panel", async () => {
    renderScope();

    row(/^ann@example\.com/).focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(portalRouter.search.acct).toBe(accountKey(BOT));
    expect(row(/^ci-bot/)).toHaveFocus();

    await userEvent.keyboard("{Enter}");
    expect(screen.getByRole("button", { name: "Decide" })).toHaveFocus();

    await userEvent.keyboard("{Escape}");
    expect(row(/^ci-bot/)).toHaveFocus();
  });

  it("keeps the decided account open and puts focus back on its row", async () => {
    portalRouter.set({ acct: accountKey(CY) });
    renderScope();

    await userEvent.click(screen.getByRole("button", { name: "Decide" }));

    expect(store.decide).toHaveBeenCalledWith([CY], { kind: "not_a_person" });
    await waitFor(() => expect(row(/^cy@example\.com/)).toHaveFocus());
    expect(panel()).toHaveTextContent("cy@example.com");
  });

  it("says once when the server held back the suggestions of a page", () => {
    store.list = listing([{ items: [ANN] }, { items: [CY], address_holders_withheld: true }]);
    renderScope();

    expect(screen.getAllByText("Suggestions are not available for these results.")).toHaveLength(1);
  });

  it("adds no such line when every page has its suggestions", () => {
    renderScope();

    expect(screen.queryByText("Suggestions are not available for these results.")).not.toBeInTheDocument();
  });

  it("reads the next page when the end of the list comes into view", () => {
    store.list = listing([{ items: [ANN] }], { hasNextPage: true });
    renderScope();

    scrollEndIntoView();

    expect(store.list.fetchNextPage).toHaveBeenCalledOnce();
  });

  it("finds a linked account that the list does not hold", () => {
    const far = match({ account_id: "far-1", source: "gitlab", email: "far@example.com" });
    store.lookup = listing([{ items: [match({ account_id: "far-10", source: "gitlab" }), far] }]);
    portalRouter.set({ acct: accountKey(far) });
    renderScope();

    expect(store.asked).toContainEqual({ q: "far-1", intent: "match", sources: ["gitlab"] });
    expect(panel()).toHaveTextContent("far@example.com");
  });

  it("says when a linked account is not found", () => {
    store.lookup = listing([{ items: [] }]);
    portalRouter.set({ acct: "gitlab:s1:gone" });
    renderScope();

    expect(screen.getByText("This account was not found. The link may be old.")).toBeInTheDocument();
  });

  it.each([
    ["", "No accounts to show yet."],
    ["zzz", "No account matches the search."],
  ])("says why the list is empty for the search %j", (query, message) => {
    store.list = listing([{ items: [] }]);
    renderScope(query);

    expect(screen.getByText(message)).toBeInTheDocument();
  });

  it("offers a retry when the list does not load", async () => {
    store.list = listing(undefined, { isError: true });
    renderScope();

    await userEvent.click(screen.getByRole("button", { name: /retry/i }));

    expect(store.list.refetch).toHaveBeenCalledOnce();
  });

  describe("on a narrow screen", () => {
    beforeEach(() => {
      store.layout = "narrow";
    });

    it("shows the list alone until an account is opened", async () => {
      renderScope();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

      await userEvent.click(row(/^cy@example\.com/));

      expect(within(screen.getByRole("dialog")).getByRole("heading")).toHaveTextContent("cy@example.com");
    });

    it("closes the account and clears it from the link", async () => {
      portalRouter.set({ acct: accountKey(CY) });
      renderScope();

      await userEvent.keyboard("{Escape}");

      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(portalRouter.search.acct).toBeUndefined();
    });
  });
});
