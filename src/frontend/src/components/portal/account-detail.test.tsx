// @vitest-environment jsdom
import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import type { AccountBinding, AttentionItem } from "@/api/identity-client";

const binding = vi.hoisted(() => ({
  q: {
    data: undefined as AccountBinding | undefined,
    isLoading: false,
    isError: false,
    error: null as unknown,
    refetch: vi.fn(),
  },
}));
vi.mock("@/queries/identity-resolution", () => ({
  useAccountBinding: () => binding.q,
}));

vi.mock("@/components/portal/account-actions", () => ({
  AccountActions: ({ candidates }: { candidates: unknown[] }) => (
    <div data-testid="account-actions" data-candidates={candidates.length} />
  ),
}));

import { AccountDetail } from "./account-detail";

const REF = {
  source: "github",
  source_id: "01900000-0000-7000-8000-00000000aa01",
  account_id: "dev-42",
};
const BOB = {
  person_id: "01900000-0000-7000-8000-0000000000b0",
  display_name: "Bob Park",
  email: "bob.park@example.com",
};

function queueItem(over: Partial<AttentionItem> = {}): AttentionItem {
  return {
    kind: "contested",
    ...REF,
    email: "dev42@example.com",
    username: null,
    candidates: [BOB],
    ...over,
  };
}

function bound(over: Partial<AccountBinding> = {}): AccountBinding {
  return { ...REF, person_id: BOB.person_id, history: [], ...over };
}

beforeEach(() => {
  binding.q.data = undefined;
  binding.q.isLoading = false;
  binding.q.isError = false;
  binding.q.error = null;
});

describe("AccountDetail", () => {
  it("passes the queue's candidates to the decision surface", () => {
    binding.q.data = bound();
    render(<AccountDetail accountRef={REF} queueItem={queueItem()} />);

    expect(screen.getByTestId("account-actions")).toHaveAttribute(
      "data-candidates",
      "1",
    );
  });

  it("offers the verbs on an empty journal when the caller vouches the account exists", () => {
    binding.q.data = bound({ person_id: null, history: [] });
    render(<AccountDetail accountRef={REF} queueItem={undefined} vouched />);

    expect(screen.queryByText(/link may be stale/i)).not.toBeInTheDocument();
    expect(screen.getByTestId("account-actions")).toBeInTheDocument();
  });

  it("reads an off-queue empty journal as a stale link, offering no verbs", () => {
    binding.q.data = bound({ person_id: null, history: [] });
    render(<AccountDetail accountRef={REF} queueItem={undefined} />);

    expect(screen.getByText(/link may be stale/i)).toBeInTheDocument();
    expect(screen.queryByTestId("account-actions")).not.toBeInTheDocument();
  });

  it("keeps an off-queue account with history actionable — decided is not stale", () => {
    binding.q.data = bound({
      person_id: null,
      history: [
        {
          person_id: BOB.person_id,
          author_person_id: "x",
          by_operator: true,
          reason: "operator-exclude",
          recorded_at: "2026-08-01T10:15:00.000000",
        },
      ],
    });
    render(<AccountDetail accountRef={REF} queueItem={undefined} />);

    expect(screen.queryByText(/link may be stale/i)).not.toBeInTheDocument();
    expect(screen.getByTestId("account-actions")).toBeInTheDocument();
  });

  it("offers a retry on a failed read", () => {
    binding.q.isError = true;
    binding.q.error = new Error("identity is down");
    render(<AccountDetail accountRef={REF} queueItem={undefined} />);

    expect(screen.getByRole("button", { name: /retry/i })).toBeInTheDocument();
  });

  it("shows the account's history under its decisions", () => {
    binding.q.data = bound({
      history: [
        {
          person_id: BOB.person_id,
          author_person_id: "x",
          by_operator: true,
          reason: "operator-merge",
          recorded_at: "2026-08-01T10:15:00.000000",
        },
      ],
    });
    render(<AccountDetail accountRef={REF} queueItem={queueItem()} />);

    expect(screen.getByText("Merged")).toBeInTheDocument();
    expect(screen.getByText("Bob Park")).toBeInTheDocument();
  });
});
