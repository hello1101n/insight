// @vitest-environment jsdom
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import "@/i18n";
import type { AccountMatch, PersonSummary } from "@/api/identity-client";

const BOB: PersonSummary = { person_id: "01900000-0000-7000-8000-0000000000b0", display_name: "Bob Park" };
const CAROL: PersonSummary = { person_id: "01900000-0000-7000-8000-0000000000c0", display_name: "Carol Chen" };
const DAN: PersonSummary = { person_id: "01900000-0000-7000-8000-0000000000d0", display_name: "Dan Ito" };

vi.mock("@/hooks/use-debounced-value", () => ({
  useDebouncedValue: <T,>(value: T) => value,
}));
vi.mock("@/queries/identity-resolution", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/queries/identity-resolution")>()),
  usePersonAccounts: () => ({ data: undefined }),
  useAccountBinding: () => ({ data: undefined, isLoading: true, isError: false, refetch: vi.fn() }),
  usePersonList: (q: string) => ({
    data: q ? { pages: [{ items: [BOB, CAROL, DAN] }] } : undefined,
    isFetching: false,
    isFetchingNextPage: false,
    isPlaceholderData: false,
    isError: false,
    hasNextPage: false,
    fetchNextPage: vi.fn(),
  }),
}));

import { AccountPanel } from "./account-panel";

const ACCOUNT: AccountMatch = {
  source: "github",
  source_id: "s1",
  account_id: "dev-1",
  email: "ann@example.com",
  person: BOB,
  address_holder: CAROL,
  excluded: false,
  bound_by_operator: false,
};

describe("the account drawer's person search", () => {
  it("says what to type before the admin types", async () => {
    render(<AccountPanel account={{ ...ACCOUNT, address_holder: null }} running={false} onDecide={vi.fn()} />);

    await userEvent.click(screen.getByRole("combobox", { name: "Someone else" }));

    expect(await screen.findByText("Type a name or email")).toBeInTheDocument();
  });

  it("hides the holder and the suggested people, and a pick only adds a suggestion", async () => {
    const onDecide = vi.fn();
    render(<AccountPanel account={ACCOUNT} running={false} onDecide={onDecide} />);

    await userEvent.click(screen.getByRole("combobox", { name: "Someone else" }));
    await userEvent.type(await screen.findByRole("combobox", { name: /^Search people/ }), "a");

    const options = await screen.findAllByRole("option");
    expect(options.map((option) => option.textContent)).toEqual(["DIDan Ito"]);

    await userEvent.click(options[0]!);

    const suggested = within(screen.getByRole("list", { name: "Suggested people" }));
    expect(suggested.getByText("Dan Ito")).toBeInTheDocument();
    expect(onDecide).not.toHaveBeenCalled();
  });
});
