// @vitest-environment jsdom
import { renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { AttentionItem } from "@/api/identity-client";
import { accountKey } from "@/lib/identities/account-key";
import { reviewRows, reviewSections } from "@/lib/identities/review-rows";

import { useReviewSelection } from "./use-review-selection";

function item(account_id: string, email: string | null): AttentionItem {
  return {
    kind: "no_source_id",
    source: "github",
    source_id: "s1",
    account_id,
    email,
    username: null,
    candidates: [],
  };
}

const A = item("a", "a@example.com");
const B1 = item("b1", "b@example.com");
const B2 = item("b2", "b@example.com");
const C = item("c", "c@example.com");

const sectionsOf = (...items: AttentionItem[]) => reviewSections(reviewRows(items));

function selected(start: {
  acct: string | undefined;
  items: AttentionItem[];
  decided?: ReadonlySet<string>;
}) {
  return renderHook(
    ({ acct, items, decided = new Set<string>() }) => useReviewSelection(acct, sectionsOf(...items), decided),
    { initialProps: start },
  );
}

const labelOf = (selection: ReturnType<typeof useReviewSelection>) =>
  selection.kind === "outside" ? "outside" : `${selection.kind}:${selection.row?.label ?? "none"}`;

describe("useReviewSelection", () => {
  it("selects the first row when the URL names no account", () => {
    const { result } = selected({ acct: undefined, items: [A, B1, C] });

    expect(labelOf(result.current)).toBe("row:a@example.com");
  });

  it("selects the row that holds the named account", () => {
    const { result } = selected({ acct: accountKey(B2), items: [A, B1, B2, C] });

    expect(labelOf(result.current)).toBe("row:b@example.com");
  });

  it("names an account outside the list as outside", () => {
    const { result } = selected({ acct: accountKey(item("zz", null)), items: [A, C] });

    expect(result.current.kind).toBe("outside");
  });

  it.each([
    ["the next row", [A, B1, B2, C], B1, [A, C], "moved:c@example.com"],
    ["the row before it when it was last", [A, C], C, [A], "moved:a@example.com"],
    ["nothing when the list is empty", [C], C, [], "moved:none"],
    ["the same row when only part of it was decided", [A, B1, B2], B1, [A, B2], "moved:b@example.com"],
  ])("moves to %s after the selected account leaves", (_case, before, named, after, expected) => {
    const acct = accountKey(named);
    const view = selected({ acct, items: before });

    view.rerender({ acct, items: after, decided: new Set([acct]) });

    expect(labelOf(view.result.current)).toBe(expected);
  });

  it("clears the selection when the selected account leaves without a decision", () => {
    const acct = accountKey(B1);
    const view = selected({ acct, items: [A, B1, C] });

    view.rerender({ acct, items: [A, C], decided: new Set([accountKey(A)]) });

    expect(labelOf(view.result.current)).toBe("moved:none");
  });

  it("follows rows that change while the selection stays", () => {
    const D = item("d", "d@example.com");
    const acct = accountKey(B1);
    const view = selected({ acct, items: [A, B1, C] });

    view.rerender({ acct, items: [A, B1, D] });
    view.rerender({ acct, items: [A, D], decided: new Set([acct]) });

    expect(labelOf(view.result.current)).toBe("moved:d@example.com");
  });

  it("treats a newly named account outside the list as outside, not as a move", () => {
    const items = [A, C];
    const view = selected({ acct: accountKey(A), items });

    view.rerender({ acct: accountKey(item("zz", null)), items });

    expect(view.result.current.kind).toBe("outside");
  });
});
