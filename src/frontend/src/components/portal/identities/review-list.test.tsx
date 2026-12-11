// @vitest-environment jsdom
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import type { AttentionItem } from "@/api/identity-client";
import { reviewRows, reviewSections } from "@/lib/identities/review-rows";
import type { ListHandle } from "@/lib/identities/use-keyboard-list";

import { ReviewList } from "./review-list";

vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getVirtualItems: () =>
      Array.from({ length: count }, (_, index) => ({ index, key: index, start: index * 60 })),
    getTotalSize: () => count * 60,
    measureElement: vi.fn(),
    scrollToIndex: vi.fn(),
  }),
}));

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
  item({ account_id: "ann-k", source: "gitlab", email: "Ann@example.com", status: "Terminated" }),
  item({ account_id: "bot-1", email: null, kind: "no_evidence", status: "inactive" }),
  item({ kind: "contested", account_id: "dev-2", email: "bo@example.com" }),
];
const SECTIONS = reviewSections(reviewRows(ITEMS));
const KEYS = SECTIONS.flatMap((section) => section.rows.map((row) => row.key));

function renderList(over: Partial<Parameters<typeof ReviewList>[0]> = {}) {
  const props = {
    sections: SECTIONS,
    selectedKey: KEYS[0] ?? null,
    selectOnArrow: true,
    checked: new Set<string>(),
    onSelect: vi.fn(),
    onCheck: vi.fn(),
    onOpen: vi.fn(),
    ...over,
  };
  const ref = createRef<ListHandle>();
  render(<ReviewList ref={ref} {...props} />);
  return { ...props, ref };
}

const row = (name: RegExp) => screen.getByRole("button", { name });

afterEach(() => vi.restoreAllMocks());

describe("ReviewList", () => {
  it("lists the sections in working order with their row counts", () => {
    renderList();

    const headers = screen
      .getAllByRole("checkbox", { name: /^select every row in/i })
      .map((box) => box.parentElement?.textContent);
    expect(headers).toEqual([
      "Two or more people have this email · 1",
      "Nobody has this email · 1",
      "No email to match · 1",
    ]);
  });

  it("describes a row by its accounts and sources, or by its one account", () => {
    renderList();

    expect(row(/ann@example\.com/)).toHaveTextContent("2 accounts · github, gitlab");
    expect(row(/bo@example\.com/)).toHaveTextContent("github · dev-2");
    expect(within(row(/^bot-1/)).getByText("github")).toBeInTheDocument();
  });

  it("marks a row when any of its accounts is inactive", () => {
    renderList();

    expect(within(row(/^bot-1/)).getByText("inactive")).toBeInTheDocument();
    expect(within(row(/ann@example\.com/)).getByText("inactive")).toBeInTheDocument();
    expect(within(row(/bo@example\.com/)).queryByText("inactive")).not.toBeInTheDocument();
  });

  it("paints the selected row and makes it the one tab stop", () => {
    renderList({ selectedKey: KEYS[1] });

    expect(row(/ann@example\.com/)).toHaveAttribute("aria-current", "true");
    expect(row(/ann@example\.com/)).toHaveAttribute("tabindex", "0");
    expect(row(/bo@example\.com/)).toHaveAttribute("tabindex", "-1");
  });

  it("selects a row on click", async () => {
    const { onSelect } = renderList();

    await userEvent.click(row(/ann@example\.com/));

    expect(onSelect).toHaveBeenCalledWith(KEYS[1]);
  });

  it("ticks one row, or every row of a section", async () => {
    const { onCheck } = renderList();

    await userEvent.click(screen.getByRole("checkbox", { name: "Select ann@example.com" }));
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Select every row in Nobody has this email" }),
    );

    expect(onCheck).toHaveBeenNthCalledWith(1, [KEYS[1]], true);
    expect(onCheck).toHaveBeenNthCalledWith(2, [KEYS[1]], true);
  });

  it.each([
    [1, "mixed", true],
    [2, "true", false],
  ])("with %i of 2 rows ticked, shows the section as %s and sets every row to %s", async (ticked, state, next) => {
    const items = [
      item({ account_id: "a", email: "a@example.com" }),
      item({ account_id: "b", email: "b@example.com" }),
    ];
    const sections = reviewSections(reviewRows(items));
    const keys = sections.flatMap((section) => section.rows.map((each) => each.key));
    const { onCheck } = renderList({
      sections,
      selectedKey: null,
      checked: new Set(keys.slice(0, ticked)),
    });

    const all = screen.getByRole("checkbox", { name: /^select every row in/i });
    expect(all).toHaveAttribute("aria-checked", state);
    await userEvent.click(all);
    expect(onCheck).toHaveBeenCalledWith(keys, next);
  });

  it("moves the selection with the arrow keys and stops at the ends", async () => {
    const { onSelect } = renderList();

    row(/bo@example\.com/).focus();
    await userEvent.keyboard("{ArrowUp}");
    expect(onSelect).not.toHaveBeenCalled();

    await userEvent.keyboard("{ArrowDown}");
    expect(onSelect).toHaveBeenLastCalledWith(KEYS[1]);

    row(/^bot-1/).focus();
    await userEvent.keyboard("{ArrowDown}");
    expect(onSelect).toHaveBeenCalledOnce();
  });

  it("keeps focus where the admin puts it after an arrow key", async () => {
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((step) => frames.push(step));
    renderList();

    row(/bo@example\.com/).focus();
    await userEvent.keyboard("{ArrowDown}");
    row(/^bot-1/).focus();
    act(() => frames.splice(0).forEach((step) => step(0)));

    expect(row(/^bot-1/)).toHaveFocus();
  });

  it("ticks the focused row with Space and opens it with Enter", async () => {
    const { onCheck, onOpen } = renderList({ checked: new Set([KEYS[0] ?? ""]) });

    row(/bo@example\.com/).focus();
    await userEvent.keyboard(" ");
    await userEvent.keyboard("{Enter}");

    expect(onCheck).toHaveBeenCalledWith([KEYS[0]], false);
    expect(onOpen).toHaveBeenCalledWith(KEYS[0]);
  });

  it("moves only the focus and the tab stop when arrows do not select", async () => {
    const { onSelect } = renderList({ selectOnArrow: false });

    row(/bo@example\.com/).focus();
    await userEvent.keyboard("{ArrowDown}");

    expect(onSelect).not.toHaveBeenCalled();
    expect(row(/ann@example\.com/)).toHaveFocus();
    expect(row(/ann@example\.com/)).toHaveAttribute("tabindex", "0");
    expect(row(/bo@example\.com/)).toHaveAttribute("tabindex", "-1");
  });

  it("says on the focused row whether it is selected, and says when Space changes it", async () => {
    renderList({ checked: new Set([KEYS[0] ?? ""]) });

    expect(row(/bo@example\.com/)).toHaveAccessibleName(/bo@example\.com, selected/);
    expect(row(/ann@example\.com/)).not.toHaveAccessibleName(/selected/);

    row(/bo@example\.com/).focus();
    await userEvent.keyboard(" ");
    expect(screen.getByRole("status")).toHaveTextContent("bo@example.com not selected");

    row(/ann@example\.com/).focus();
    await userEvent.keyboard(" ");
    expect(screen.getByRole("status")).toHaveTextContent("ann@example.com selected");
  });

  it("opens a row once while Enter is held", async () => {
    const { onOpen } = renderList();

    row(/bo@example\.com/).focus();
    await userEvent.keyboard("{Enter>3/}");

    expect(onOpen).toHaveBeenCalledOnce();
  });

  it("moves keyboard focus to the row it is asked for", () => {
    const { ref } = renderList();

    act(() => ref.current?.focusRow(KEYS[2] ?? ""));

    expect(row(/^bot-1/)).toHaveFocus();
  });
});
