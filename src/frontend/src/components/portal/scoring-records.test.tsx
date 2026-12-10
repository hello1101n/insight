// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ScoreRecordsPage } from "@/api/scoring-client";
import "@/i18n";
import { scrollEndIntoView, scrollEndOutOfView } from "@/test/intersection-observer";

const fetchScoreRecords = vi.hoisted(() => vi.fn());

vi.mock("@/api/scoring-client", () => ({ fetchScoreRecords }));

import { ScoringRecordsDialog } from "./scoring-records";

const TARGET = {
  personId: "p-1",
  personName: "Ada Example",
  metricId: "m-1",
  label: "Review wait",
};

function recordsPage(first: number, next: string | null): ScoreRecordsPage {
  return {
    records: [1, 2].map((offset) => ({
      ref: `T-${first + offset}`,
      title: `Task ${first + offset}`,
      date: "2026-06-06",
    })),
    next_cursor: next,
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

async function openDrawer() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <ScoringRecordsDialog target={TARGET} onClose={() => undefined} />
    </QueryClientProvider>,
  );
  await screen.findByText("T-1");
}

function cursors(): Array<string | undefined> {
  return fetchScoreRecords.mock.calls.map(([query]) => (query as { cursor?: string }).cursor);
}

describe("ScoringRecordsDialog", () => {
  beforeEach(() => {
    fetchScoreRecords.mockReset();
  });

  afterEach(() => {
    act(scrollEndOutOfView);
  });

  it("requests the next page when the end of the list comes into view", async () => {
    fetchScoreRecords
      .mockResolvedValueOnce(recordsPage(0, "c-2"))
      .mockResolvedValueOnce(recordsPage(2, null));
    await openDrawer();
    expect(cursors()).toEqual([undefined]);

    act(scrollEndIntoView);

    expect(await screen.findByText("T-3")).toBeInTheDocument();
    expect(cursors()).toEqual([undefined, "c-2"]);
    expect(screen.getByText("4 records")).toBeInTheDocument();
  });

  it("requests no page while a page loads", async () => {
    const second = deferred<ScoreRecordsPage>();
    fetchScoreRecords
      .mockResolvedValueOnce(recordsPage(0, "c-2"))
      .mockReturnValueOnce(second.promise);
    await openDrawer();

    act(scrollEndIntoView);
    await waitFor(() => expect(fetchScoreRecords).toHaveBeenCalledTimes(2));
    act(scrollEndOutOfView);
    act(scrollEndIntoView);

    expect(fetchScoreRecords).toHaveBeenCalledTimes(2);

    await act(async () => second.resolve(recordsPage(2, null)));
    expect(await screen.findByText("T-3")).toBeInTheDocument();
    expect(fetchScoreRecords).toHaveBeenCalledTimes(2);
  });

  it("requests no page on the last page", async () => {
    fetchScoreRecords.mockResolvedValueOnce(recordsPage(0, null));
    await openDrawer();

    act(scrollEndIntoView);

    expect(fetchScoreRecords).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("button", { name: "More records" })).not.toBeInTheDocument();
  });

  it("loads the next page from the button when the end does not come into view", async () => {
    const user = userEvent.setup();
    fetchScoreRecords
      .mockResolvedValueOnce(recordsPage(0, "c-2"))
      .mockResolvedValueOnce(recordsPage(2, null));
    await openDrawer();

    await user.click(screen.getByRole("button", { name: "More records" }));

    expect(await screen.findByText("T-3")).toBeInTheDocument();
    expect(cursors()).toEqual([undefined, "c-2"]);
  });

  it("stops after a next page that fails and loads it again on a retry", async () => {
    const user = userEvent.setup();
    fetchScoreRecords
      .mockResolvedValueOnce(recordsPage(0, "c-2"))
      .mockRejectedValueOnce(new Error("refused"))
      .mockResolvedValueOnce(recordsPage(2, null));
    await openDrawer();

    act(scrollEndIntoView);

    expect(await screen.findByRole("alert")).toHaveTextContent("More records could not be loaded.");
    expect(screen.getByText("T-1")).toBeInTheDocument();
    expect(fetchScoreRecords).toHaveBeenCalledTimes(2);

    await user.click(screen.getByRole("button", { name: "Retry" }));

    expect(await screen.findByText("T-3")).toBeInTheDocument();
    expect(cursors()).toEqual([undefined, "c-2", "c-2"]);
  });
});
