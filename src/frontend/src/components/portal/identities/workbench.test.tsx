// @vitest-environment jsdom
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useMemo, useSyncExternalStore } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import type {
  AttentionItem,
  AttentionResponse,
  CorrectionResponse,
  PersonSummary,
  WireAccountRef,
  WireBinding,
} from "@/api/identity-client";
import { QUEUE_FIRST_PAGE } from "@/api/identity-client";
import { accountKey } from "@/lib/identities/account-key";

const store = vi.hoisted(() => ({
  data: undefined as AttentionResponse | undefined,
  isError: false,
  waiting: null as string | null,
  limit: 0,
  refetch: vi.fn(),
  bind: vi.fn(),
  exclude: vi.fn(),
  layout: "wide",
  readers: new Set<() => void>(),
}));

vi.mock("@tanstack/react-router", async () => {
  const { portalRouterMock } = await import("@/test/portal-router");
  return portalRouterMock();
});
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({ index, key: index, start: index * 60 })),
    getTotalSize: () => count * 60,
    measureElement: vi.fn(),
    scrollToIndex: vi.fn(),
  }),
}));
vi.mock("@gears-frontx/ui-kit", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@gears-frontx/ui-kit")>()),
  toast: { add: vi.fn() },
}));
vi.mock("@/lib/portal/use-shell-layout", () => ({ useShellLayout: () => store.layout }));
vi.mock("@/queries/identity-resolution", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/queries/identity-resolution")>()),
  useAttention: (limit: number, sources: readonly string[] = []) => {
    store.limit = limit;
    const data = useSyncExternalStore(
      (read) => {
        store.readers.add(read);
        return () => store.readers.delete(read);
      },
      () => store.data,
    );
    const picked = sources.join(",");
    const read = useMemo(
      () =>
        data && picked
          ? { ...data, items: data.items.filter((each) => picked.split(",").includes(each.source)) }
          : data,
      [data, picked],
    );
    const waiting = store.waiting === picked;
    return {
      data: store.isError || waiting ? undefined : read,
      isLoading: waiting,
      isError: store.isError,
      isFetching: false,
      isPlaceholderData: false,
      refetch: store.refetch,
    };
  },
  useAccountSources: () => ({ data: ["github", "gitlab"], isError: false }),
  useBindAccounts: () => ({ mutateAsync: store.bind }),
  useExcludeAccount: () => ({ mutateAsync: store.exclude }),
  useDetachAccount: () => ({ mutateAsync: vi.fn() }),
  usePersonAccounts: () => ({ data: undefined }),
  usePersonAccountsMany: () => ({ ready: true, failed: false, accounts: [], refetch: vi.fn() }),
  useMergePersons: () => ({ mutateAsync: vi.fn() }),
}));
vi.mock("@/components/portal/person-picker", () => ({
  PersonPicker: () => <div>person search</div>,
}));
vi.mock("@/components/portal/identities/account-scope", () => ({
  AccountScope: ({ query, sources }: { query: string; sources: readonly string[] }) => (
    <div>
      account scope {query} {sources.join(",")}
    </div>
  ),
}));
vi.mock("@/components/portal/identities/people-scope", () => ({
  PeopleScope: ({ query }: { query: string }) => <div>people scope {query}</div>,
}));

import { portalRouter } from "@/test/portal-router";

import { Workbench } from "./workbench";

const CAROL: PersonSummary = {
  person_id: "01900000-0000-7000-8000-0000000000c0",
  display_name: "Carol Chen",
};
const DAN: PersonSummary = {
  person_id: "01900000-0000-7000-8000-0000000000d0",
  display_name: "Dan Ito",
};

function item(over: Partial<AttentionItem>): AttentionItem {
  return {
    kind: "no_source_id",
    source: "github",
    source_id: "s1",
    account_id: "dev-1",
    email: "ann@example.com",
    username: null,
    candidates: [CAROL],
    ...over,
  };
}

const ANN_GH = item({ account_id: "ann-gh", email: "ann@example.com" });
const ANN_GL = item({ account_id: "ann-gl", source: "gitlab", email: "ann@example.com" });
const BO = item({ account_id: "bo", email: "bo@example.com" });
const CY = item({ account_id: "cy", email: "cy@example.com" });

function publish(items: AttentionItem[], over: Partial<AttentionResponse> = {}) {
  store.data = {
    items,
    rates: { observed: 60, bound: 55, pending: 3, no_source_id: 2, no_evidence: 1, excluded: 4 },
    ...over,
  };
  for (const read of store.readers) read();
}

function decided(refs: readonly WireAccountRef[]): CorrectionResponse {
  const keys = new Set(
    refs.map((ref) => accountKey({ source: ref.source, source_id: ref.source_id, account_id: ref.id })),
  );
  const left = (store.data?.items ?? []).filter((each) => !keys.has(accountKey(each)));
  act(() => publish(left));
  return {
    applied: refs.length,
    already_decided: 0,
    items: refs.map((ref) => ({ ...ref, account_id: ref.id, outcome: "applied" })),
  };
}

const row = (name: RegExp) => screen.getByRole("button", { name });
const panel = () => screen.getByRole("heading", { level: 2 });

beforeEach(() => {
  portalRouter.reset("/manage/identities");
  store.isError = false;
  store.waiting = null;
  store.layout = "wide";
  store.refetch.mockReset();
  store.bind.mockReset().mockImplementation(({ bindings }: { bindings: WireBinding[] }) =>
    Promise.resolve(decided(bindings.map((binding) => binding.account))),
  );
  store.exclude.mockReset().mockImplementation(({ account }: { account: WireAccountRef }) =>
    Promise.resolve(decided([account])),
  );
  vi.spyOn(window, "requestAnimationFrame").mockImplementation((step) => {
    step(0);
    return 0;
  });
  publish([ANN_GH, ANN_GL, BO, CY]);
});

describe("Workbench", () => {
  it("counts the rows to review on the scope control", () => {
    render(<Workbench />);

    expect(screen.getByRole("tab", { name: "To review 4" })).toHaveAttribute("aria-selected", "true");
  });

  it("says how many accounts have a person, wait for review, or are not a person", () => {
    render(<Workbench />);

    expect(
      screen.getByText("55 of 60 accounts have a person · 4 to review · 4 not a person"),
    ).toBeInTheDocument();
  });

  it("marks a count the server cut short", () => {
    publish([ANN_GH, BO], { items_truncated: true });
    render(<Workbench />);

    expect(screen.getByRole("tab", { name: "To review 2+" })).toBeInTheDocument();
    expect(screen.getByText(/· 2\+ to review ·/)).toBeInTheDocument();
  });

  it.each([
    ["Accounts", "/manage/identities/accounts", "account scope ann github"],
    ["People", "/manage/identities/people", "people scope ann"],
  ])("opens the %s scope and keeps the search and sources", async (tab, path, body) => {
    portalRouter.set({ find: "ann", src: "github", acct: "x" });
    const view = render(<Workbench />);

    await userEvent.click(screen.getByRole("tab", { name: tab }));

    expect(portalRouter.pathname).toBe(path);
    expect(portalRouter.search).toEqual({ find: "ann", src: "github" });
    view.rerender(<Workbench scope={path.split("/").at(-1)} />);
    expect(screen.getByText(body)).toBeInTheDocument();
  });

  it("searches people by name or email, with no sources filter", () => {
    render(<Workbench scope="people" />);

    expect(screen.getByRole("searchbox", { name: "Search by name or email" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /sources/i })).not.toBeInTheDocument();
  });

  it("selects the first row on load", () => {
    render(<Workbench />);

    expect(panel()).toHaveTextContent("ann@example.com");
    expect(row(/^ann@example\.com/)).toHaveAttribute("aria-current", "true");
  });

  it("opens the row a click selects and replaces the URL entry", async () => {
    render(<Workbench />);

    await userEvent.click(row(/^bo@example\.com/));

    expect(panel()).toHaveTextContent("bo@example.com");
    expect(portalRouter.search.acct).toBe(accountKey(BO));
    expect(portalRouter.navigations.at(-1)).toMatchObject({ replace: true });
  });

  it("opens the row of an account a link names", () => {
    portalRouter.set({ acct: accountKey(ANN_GL) });
    render(<Workbench />);

    expect(panel()).toHaveTextContent("ann@example.com");
  });

  it("opens an account outside the review list in the accounts scope", () => {
    portalRouter.set({ acct: "github:s1:zz", find: "zz" });
    render(<Workbench />);

    expect(portalRouter.pathname).toBe("/manage/identities/accounts");
    expect(portalRouter.search).toEqual({ acct: "github:s1:zz", find: "zz" });
    expect(portalRouter.navigations.at(-1)).toMatchObject({ replace: true });
  });

  it("filters the rows by the search and says when none match", async () => {
    render(<Workbench />);

    await userEvent.type(screen.getByRole("searchbox"), "gitlab");
    expect(screen.queryByRole("button", { name: /^bo@example\.com/ })).not.toBeInTheDocument();
    expect(row(/^ann@example\.com/)).toBeInTheDocument();
    expect(portalRouter.search.find).toBe("gitlab");

    await userEvent.type(screen.getByRole("searchbox"), "zzz");
    expect(screen.getByText("No row matches the search.")).toBeInTheDocument();
  });

  it("clears a selection the search hides and stays in review", async () => {
    portalRouter.set({ acct: accountKey(BO) });
    render(<Workbench />);

    await userEvent.type(screen.getByRole("searchbox"), "gitlab");

    expect(portalRouter.search.acct).toBeUndefined();
    expect(portalRouter.pathname).toBe("/manage/identities");
  });

  it("keeps the rows while a new sources filter loads, then clears a selection it hides", () => {
    portalRouter.set({ acct: accountKey(BO) });
    render(<Workbench />);

    store.waiting = "gitlab";
    act(() => portalRouter.set({ src: "gitlab" }));
    expect(panel()).toHaveTextContent("bo@example.com");

    store.waiting = null;
    act(() => publish([ANN_GH, ANN_GL, BO, CY]));
    expect(screen.queryByRole("button", { name: /^bo@example\.com/ })).not.toBeInTheDocument();
    expect(portalRouter.search.acct).toBeUndefined();
    expect(portalRouter.pathname).toBe("/manage/identities");
  });

  it("keeps the rows when a read fails and stays in review after a retry", async () => {
    portalRouter.set({ acct: accountKey(BO) });
    const view = render(<Workbench />);

    store.isError = true;
    view.rerender(<Workbench />);
    expect(screen.getByText("The list of accounts to review did not load.")).toBeInTheDocument();
    expect(panel()).toHaveTextContent("bo@example.com");

    await userEvent.click(screen.getByRole("button", { name: /retry/i }));
    store.isError = false;
    act(() => publish([ANN_GH, ANN_GL, CY]));

    expect(store.refetch).toHaveBeenCalledOnce();
    expect(portalRouter.search.acct).toBeUndefined();
    expect(portalRouter.pathname).toBe("/manage/identities");
  });

  it.each<[string, () => Promise<void> | void]>([
    ["the search", () => userEvent.type(screen.getByRole("searchbox"), "example")],
    ["the sources filter", () => act(() => portalRouter.set({ src: "github" }))],
  ])("clears the ticks when %s changes", async (_case, change) => {
    render(<Workbench />);
    await userEvent.click(screen.getByRole("checkbox", { name: "Select bo@example.com" }));
    expect(screen.getByRole("region", { name: "1 selected" })).toBeInTheDocument();

    await change();

    expect(screen.queryByRole("region", { name: /selected/ })).not.toBeInTheDocument();
  });

  it("drops the tick of a row that leaves the list", async () => {
    render(<Workbench />);
    await userEvent.click(screen.getByRole("checkbox", { name: "Select bo@example.com" }));
    await userEvent.click(screen.getByRole("checkbox", { name: "Select cy@example.com" }));

    act(() => publish([ANN_GH, ANN_GL, CY]));
    act(() => publish([ANN_GH, ANN_GL, BO, CY]));

    expect(screen.getByRole("region", { name: "1 selected" })).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: "Select bo@example.com" })).not.toBeChecked();
  });

  it("leaves the focus alone after a decision that failed", async () => {
    store.bind.mockReset().mockRejectedValue(new Error("down"));
    portalRouter.set({ acct: accountKey(BO) });
    render(<Workbench />);

    await userEvent.click(screen.getByRole("button", { name: "Assign" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Assign" })).toBeEnabled());
    const search = screen.getByRole("searchbox");
    search.focus();
    act(() => publish([ANN_GH, ANN_GL, BO, CY].map((each) => ({ ...each }))));

    expect(search).toHaveFocus();
  });

  it("assigns in one click and opens the next row with focus in the list", async () => {
    portalRouter.set({ acct: accountKey(BO) });
    render(<Workbench />);

    await userEvent.click(screen.getByRole("button", { name: "Assign" }));

    await waitFor(() => expect(panel()).toHaveTextContent("cy@example.com"));
    expect(store.bind).toHaveBeenCalledOnce();
    expect(portalRouter.search.acct).toBe(accountKey(CY));
    expect(row(/^cy@example\.com/)).toHaveFocus();
  });

  it("ignores the second click of a double click, which lands on the next row", async () => {
    portalRouter.set({ acct: accountKey(BO) });
    render(<Workbench />);

    await userEvent.click(screen.getByRole("button", { name: "Assign" }));
    await waitFor(() => expect(panel()).toHaveTextContent("cy@example.com"));
    fireEvent.click(screen.getByRole("button", { name: "Assign" }), { detail: 2 });

    expect(store.bind).toHaveBeenCalledOnce();
    expect(panel()).toHaveTextContent("cy@example.com");
  });

  it("moves to the row before when the last row is decided, then to nothing", async () => {
    publish([BO, CY]);
    portalRouter.set({ acct: accountKey(CY) });
    render(<Workbench />);

    await userEvent.click(screen.getByRole("button", { name: "Not a person" }));
    await waitFor(() => expect(panel()).toHaveTextContent("bo@example.com"));

    await userEvent.click(screen.getByRole("button", { name: "Not a person" }));
    await waitFor(() => expect(screen.getByText("Nothing to review")).toBeInTheDocument());
    expect(portalRouter.search.acct).toBeUndefined();
  });

  it("decides every ticked row from the selection bar and clears the bar", async () => {
    render(<Workbench />);

    await userEvent.click(screen.getByRole("checkbox", { name: "Select every row in Nobody has this email" }));
    expect(screen.getByRole("region", { name: "3 selected" })).toBeInTheDocument();
    await userEvent.click(
      within(screen.getByRole("region", { name: "3 selected" })).getByRole("button", { name: "Not a person" }),
    );

    const confirm = screen.getByRole("dialog");
    await userEvent.click(within(confirm).getByRole("button", { name: "Mark as not a person" }));

    expect(store.exclude).toHaveBeenCalledTimes(4);
    await waitFor(() => expect(screen.getByText("Nothing to review")).toBeInTheDocument());
  });

  it("drives the list from the keyboard", async () => {
    render(<Workbench />);

    row(/^ann@example\.com/).focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(panel()).toHaveTextContent("bo@example.com");
    expect(row(/^bo@example\.com/)).toHaveFocus();

    await userEvent.keyboard(" ");
    expect(screen.getByRole("region", { name: "1 selected" })).toBeInTheDocument();

    await userEvent.keyboard("{Enter}");
    expect(screen.getByRole("button", { name: "Assign" })).toHaveFocus();

    await userEvent.keyboard("{Escape}");
    expect(row(/^bo@example\.com/)).toHaveFocus();
  });

  it.each([
    ["menu", "More", "menuitem"],
    ["dialog", "Same person: merge", "dialog"],
  ])("closes only a %s opened from the panel on Escape", async (_case, opener, role) => {
    vi.mocked(window.requestAnimationFrame).mockRestore();
    publish([item({ account_id: "bo", email: "bo@example.com", candidates: [CAROL, DAN] })]);
    render(<Workbench />);

    await userEvent.click(screen.getByRole("button", { name: opener }));
    expect(await screen.findByRole(role)).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");

    await waitFor(() => expect(screen.queryByRole(role)).not.toBeInTheDocument());
    await act(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(row(/^bo@example\.com/)).not.toHaveFocus();
    expect(screen.getByRole("button", { name: opener })).toHaveFocus();
  });

  it("asks for a longer list while the server holds more rows", async () => {
    publish([ANN_GH], { items_truncated: true });
    render(<Workbench />);
    expect(store.limit).toBe(QUEUE_FIRST_PAGE);

    await userEvent.click(screen.getByRole("button", { name: "Show more" }));

    expect(store.limit).toBe(QUEUE_FIRST_PAGE * 2);
  });

  it("goes back to the first rows when the longer list does not load", async () => {
    publish([ANN_GH], { items_truncated: true });
    const view = render(<Workbench />);
    await userEvent.click(screen.getByRole("button", { name: "Show more" }));

    store.isError = true;
    view.rerender(<Workbench />);
    expect(screen.getByText(/the longer list did not load/i)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /retry/i }));

    expect(store.limit).toBe(QUEUE_FIRST_PAGE);
    expect(store.refetch).not.toHaveBeenCalled();
  });

  it("warns when the server read only part of the accounts", () => {
    publish([ANN_GH], { truncated: true });
    render(<Workbench />);

    expect(screen.getByText(/these counts do not cover all accounts/i)).toBeInTheDocument();
  });

  it("offers a retry when the list does not load", async () => {
    store.isError = true;
    render(<Workbench />);

    await userEvent.click(screen.getByRole("button", { name: /retry/i }));

    expect(store.refetch).toHaveBeenCalledOnce();
  });

  describe("on a narrow screen", () => {
    beforeEach(() => {
      store.layout = "narrow";
    });

    it("shows the list alone until a row is opened", async () => {
      render(<Workbench />);
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

      await userEvent.click(row(/^bo@example\.com/));

      expect(within(screen.getByRole("dialog")).getByRole("heading")).toHaveTextContent("bo@example.com");
    });

    it("moves the focus with the arrow keys and opens a row only on Enter", async () => {
      render(<Workbench />);

      row(/^ann@example\.com/).focus();
      await userEvent.keyboard("{ArrowDown}");

      expect(row(/^bo@example\.com/)).toHaveFocus();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(portalRouter.search.acct).toBeUndefined();

      await userEvent.keyboard("{Enter}");
      expect(within(screen.getByRole("dialog")).getByRole("heading")).toHaveTextContent("bo@example.com");
    });

    it("opens the next row in the dialog after a decision", async () => {
      portalRouter.set({ acct: accountKey(BO) });
      render(<Workbench />);

      await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Assign" }));

      await waitFor(() =>
        expect(within(screen.getByRole("dialog")).getByRole("heading")).toHaveTextContent("cy@example.com"),
      );
    });
  });
});
