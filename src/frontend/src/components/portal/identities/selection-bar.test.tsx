// @vitest-environment jsdom
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import "@/i18n";
import type { AttentionItem, PersonSummary } from "@/api/identity-client";
import { reviewRows } from "@/lib/identities/review-rows";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";

import { SelectionBar } from "./selection-bar";

vi.mock("@/components/portal/person-picker", () => ({
  PersonPicker: ({ onPick }: { onPick: (person: PersonSummary) => void }) => (
    <button type="button" onClick={() => onPick(CAROL)}>
      Pick Carol Chen
    </button>
  ),
}));

const CAROL: PersonSummary = {
  person_id: "01900000-0000-7000-8000-0000000000c0",
  display_name: "Carol Chen",
};

function item(over: Partial<AttentionItem>): AttentionItem {
  return {
    kind: "no_source_id",
    source: "github",
    source_id: "s1",
    account_id: "dev-1",
    email: "ann@example.com",
    username: null,
    candidates: [],
    ...over,
  };
}

const ITEMS = [
  item({ account_id: "dev-1", email: "ann@example.com" }),
  item({ account_id: "ann-k", source: "gitlab", email: "ann@example.com" }),
  item({ account_id: "bot-1", email: null }),
];
const ROWS = reviewRows(ITEMS);
const CLEAN: SequenceReport = {
  outcome: { applied: 3, already_decided: 0, items: [] },
  failure: null,
};

function renderBar(over: Partial<Parameters<typeof SelectionBar>[0]> = {}) {
  const props = {
    rows: ROWS,
    running: false,
    onDecide: vi.fn().mockResolvedValue(CLEAN),
    onClear: vi.fn(),
    ...over,
  };
  render(<SelectionBar {...props} />);
  return props;
}

describe("SelectionBar", () => {
  it("counts the selected rows", () => {
    renderBar();

    expect(screen.getByRole("region", { name: "2 selected" })).toBeInTheDocument();
  });

  it("assigns every account of the selected rows after the admin confirms the person", async () => {
    const { onDecide } = renderBar();

    await userEvent.click(screen.getByRole("button", { name: "Assign to a person" }));
    expect(screen.getByRole("dialog")).toHaveTextContent("Assign 3 accounts to a person");
    await userEvent.click(screen.getByRole("button", { name: "Pick Carol Chen" }));

    const confirm = screen.getByRole("dialog");
    expect(confirm).toHaveTextContent("Assign 3 accounts to Carol Chen?");
    expect(onDecide).not.toHaveBeenCalled();
    await userEvent.click(within(confirm).getByRole("button", { name: "Assign" }));

    expect(onDecide).toHaveBeenCalledWith(ITEMS, { kind: "assign", person: CAROL });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("marks every selected account as not a person after a confirm that counts them", async () => {
    const { onDecide } = renderBar();

    await userEvent.click(screen.getByRole("button", { name: "Not a person" }));
    const confirm = screen.getByRole("dialog");
    expect(confirm).toHaveTextContent("Mark 3 accounts as not a person?");
    await userEvent.click(within(confirm).getByRole("button", { name: "Mark as not a person" }));

    expect(onDecide).toHaveBeenCalledWith(ITEMS, { kind: "not_a_person" });
  });

  it("keeps the dialog open with the reason when the decision stops", async () => {
    const onDecide = vi.fn().mockResolvedValue({
      outcome: { applied: 0, already_decided: 0, items: [] },
      failure: "The account is locked.",
    });
    renderBar({ onDecide });

    await userEvent.click(screen.getByRole("button", { name: "Not a person" }));
    await userEvent.click(screen.getByRole("button", { name: "Mark as not a person" }));

    expect(screen.getByRole("dialog")).toHaveTextContent("The account is locked.");
  });

  it.each([
    ["no account has a person", ITEMS],
    ["only some accounts have a person", ITEMS.map((account, at) => (at === 0 ? { ...account, bound_to: CAROL.person_id } : account))],
  ])("offers no keep when %s", (_case, accounts) => {
    renderBar({ rows: reviewRows(accounts) });

    expect(screen.queryByRole("button", { name: "Keep with their person" })).not.toBeInTheDocument();
  });

  it("keeps every account with its person after a confirm", async () => {
    const held = ITEMS.map((account) => ({ ...account, bound_to: CAROL.person_id }));
    const { onDecide } = renderBar({ rows: reviewRows(held) });

    await userEvent.click(screen.getByRole("button", { name: "Keep with their person" }));
    await userEvent.click(screen.getByRole("button", { name: "Keep" }));

    expect(onDecide).toHaveBeenCalledWith(held, { kind: "keep" });
  });

  it("keeps every decision button secondary, so the panel keeps the one primary action", () => {
    renderBar({ rows: reviewRows(ITEMS.map((each) => ({ ...each, bound_to: CAROL.person_id }))) });

    const bar = screen.getByRole("region");
    for (const name of ["Assign to a person", "Keep with their person", "Not a person"]) {
      expect(within(bar).getByRole("button", { name }).className).toMatch(/variantSecondary/);
    }
  });

  it("clears the selection", async () => {
    const { onClear } = renderBar();

    await userEvent.click(screen.getByRole("button", { name: "Clear" }));

    expect(onClear).toHaveBeenCalledOnce();
  });

  it("locks every action while a decision runs", () => {
    renderBar({ running: true });

    for (const name of ["Assign to a person", "Not a person", "Clear"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
  });
});
