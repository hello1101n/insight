import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { DashboardRead, DashboardWidget } from "@/api/custom-client";
import FrontxBoard from "@/components/custom/frontx-board";
import { dashboardReadQuery } from "@/queries/custom";
import { wrapper } from "@/test/alerts";

const fx = vi.hoisted(() => ({ roots: 0, loads: [] as Promise<unknown>[] }));

vi.mock("@gears-frontx/frontx-dashboard-root", async (importOriginal) => {
  const real =
    await importOriginal<
      typeof import("@gears-frontx/frontx-dashboard-root")
    >();
  return {
    ...real,
    DashboardRoot: class extends real.DashboardRoot {
      constructor(
        ...options: ConstructorParameters<typeof real.DashboardRoot>
      ) {
        super(...options);
        fx.roots += 1;
      }

      load(dashboardId: string) {
        const loading = super.load(dashboardId);
        fx.loads.push(loading);
        return loading;
      }
    },
    loadWidgetParts: vi.fn(async () => []),
  };
});

const fetchWithAuth = vi.hoisted(() => vi.fn());
vi.mock("@/api/fetch-with-auth", () => ({ fetchWithAuth }));

const WIDGETS: DashboardWidget[] = [
  {
    id: "w1",
    name: "Deploys",
    body: { type: "line", metric: "m", x: "bucket", y: "deploys" },
  },
  {
    id: "w2",
    name: "Lead time",
    body: { type: "line", metric: "m", x: "bucket", y: "hours" },
  },
];

const readOf = (widgets: string[]): DashboardRead => ({
  name: "Board",
  body: { title: "Board", items: widgets.map((widget) => ({ widget })) },
  tags: [],
  ownerPersonId: null,
  ownerName: null,
  access: "owner",
  visibility: null,
  folders: [],
  carries: false,
});

// INVARIANT: the observer records each loader as React adds it, so a loader that a later commit removes still counts.
function watchLoaders(inside: (status: Element) => boolean) {
  const seen: Element[] = [];
  const observer = new MutationObserver((records) => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (!(node instanceof Element)) continue;
        const statuses = [node, ...node.querySelectorAll("[role=status]")];
        seen.push(
          ...statuses.filter(
            (status) =>
              status.getAttribute("role") === "status" && inside(status)
          )
        );
      }
    }
  });
  observer.observe(document.body, { childList: true, subtree: true });
  return { seen, stop: () => observer.disconnect() };
}

const outsideCells = (status: Element) =>
  status.closest("[data-cell-frame]") === null;

const inFramelessCell = (status: Element) =>
  status.closest('[data-cell-frame="none"]') !== null;

const CANNOT = "This widget couldn't be loaded.";

beforeEach(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    }
  );
  fetchWithAuth.mockImplementation(
    async () =>
      new Response(JSON.stringify({ items: WIDGETS }), {
        headers: { "Content-Type": "application/json" },
      })
  );
});

describe("FrontxBoard on the FrontX runtime", () => {
  it("shows an edited board and another board without a page reload, on one root", async () => {
    const view = render(
      <FrontxBoard id="board-a" read={readOf(["w1"])} range={undefined} />,
      { wrapper }
    );
    expect(
      await screen.findByText("Deploys", {}, { timeout: 5000 })
    ).toBeInTheDocument();
    expect(screen.queryByText("Lead time")).not.toBeInTheDocument();

    view.rerender(
      <FrontxBoard id="board-a" read={readOf(["w1", "w2"])} range={undefined} />
    );
    expect(
      await screen.findByText("Lead time", {}, { timeout: 5000 })
    ).toBeInTheDocument();
    expect(screen.getByText("Deploys")).toBeInTheDocument();

    view.rerender(
      <FrontxBoard id="board-b" read={readOf(["w2"])} range={undefined} />
    );
    await waitFor(
      () => expect(screen.queryByText("Deploys")).not.toBeInTheDocument(),
      { timeout: 5000 }
    );
    expect(
      await screen.findByText("Lead time", {}, { timeout: 5000 })
    ).toBeInTheDocument();
    view.unmount();

    render(
      <FrontxBoard id="board-b" read={readOf(["w2"])} range={undefined} />,
      { wrapper }
    );
    expect(
      await screen.findByText("Lead time", {}, { timeout: 5000 })
    ).toBeInTheDocument();
    expect(fx.roots).toBe(1);
  }, 20_000);

  it("keeps the frame and title of a stat whose caption follows the range, and draws no board loader, when the range changes", async () => {
    const stat: DashboardWidget = {
      id: "s1",
      name: "Deploys",
      body: { type: "stat", metric: "m", value: "n", value_of: "last_period" },
      clock: { field: "day", from: "metric" },
    };
    fetchWithAuth.mockImplementation(
      async (_url: string, init?: RequestInit) =>
        new Response(
          JSON.stringify(
            init?.method === "POST"
              ? { columns: ["bucket", "n"], rows: [["2026-01-01", 3]] }
              : { items: [stat] }
          ),
          { headers: { "Content-Type": "application/json" } }
        )
    );
    const read: DashboardRead = {
      ...readOf(["s1"]),
      body: {
        title: "Board",
        items: [{ widget: "s1" }],
        time_ranges: ["P30D", "PQC"],
      },
    };
    const view = render(<FrontxBoard id="board-r" read={read} range="P30D" />, {
      wrapper,
    });
    expect(
      await screen.findByText(CANNOT, {}, { timeout: 8000 })
    ).toBeInTheDocument();
    const title = screen.getByText("Deploys");
    const loads = fx.loads.length;
    const boardLoaders = watchLoaders(outsideCells);

    view.rerender(<FrontxBoard id="board-r" read={read} range="PQC" />);
    await waitFor(() => expect(fx.loads.length).toBeGreaterThan(loads));
    await act(async () => {
      await fx.loads.at(-1);
    });
    expect(
      await screen.findByText(CANNOT, {}, { timeout: 8000 })
    ).toBeInTheDocument();
    boardLoaders.stop();

    expect(boardLoaders.seen).toEqual([]);
    expect(screen.getByText("Deploys")).toBe(title);
  }, 20_000);

  it("never draws a loader in a text item, from the first frame until the widget under it settles", async () => {
    const frameless = watchLoaders(inFramelessCell);
    const read: DashboardRead = {
      ...readOf([]),
      body: {
        title: "Board",
        items: [{ text: "Notes for the team" }, { widget: "w1" }],
      },
    };

    render(<FrontxBoard id="board-t" read={read} range={undefined} />, {
      wrapper,
    });
    await waitFor(() => expect(screen.getAllByText(CANNOT)).toHaveLength(2), {
      timeout: 8000,
    });
    frameless.stop();

    expect(document.querySelector('[data-cell-frame="none"]')).not.toBeNull();
    expect(frameless.seen).toEqual([]);
  }, 20_000);

  it("words a cell that cannot be shown and its larger view as the current board does", async () => {
    render(
      <FrontxBoard id="board-c" read={readOf(["w1"])} range={undefined} />,
      { wrapper }
    );

    expect(
      await screen.findByText(
        "This widget couldn't be loaded.",
        {},
        { timeout: 8000 }
      )
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Expand Deploys" })
    ).toBeInTheDocument();
  }, 20_000);

  function showEditable(answerPut: () => Promise<Response>) {
    const read = readOf(["w1"]);
    let stored = read.body;
    const puts: unknown[] = [];
    fetchWithAuth.mockImplementation(
      async (url: string, init?: RequestInit) => {
        if (init?.method === "PUT") {
          const sent = JSON.parse(String(init.body)) as {
            body: DashboardRead["body"];
          };
          puts.push(sent);
          const answer = await answerPut();
          if (answer.ok) stored = sent.body;
          return answer;
        }
        const body = url.endsWith("/board-e")
          ? { name: "Board", body: stored, access: "owner" }
          : url.endsWith("/dependents")
            ? { holders: [], hidden: 0 }
            : { items: WIDGETS };
        return new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        });
      }
    );
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false, staleTime: 60 * 60_000 },
        mutations: { retry: false },
      },
    });
    client.setQueryData(dashboardReadQuery("board-e").queryKey, read);
    function Page() {
      const { data } = useQuery(dashboardReadQuery("board-e"));
      return data ? (
        <FrontxBoard id="board-e" read={data} range={undefined} />
      ) : null;
    }
    render(
      <QueryClientProvider client={client}>
        <Page />
      </QueryClientProvider>
    );
    return puts;
  }

  async function pickFullWidth(user: ReturnType<typeof userEvent.setup>) {
    const more = await screen.findByRole(
      "button",
      { name: "More for Deploys" },
      { timeout: 5000 }
    );
    more.focus();
    await user.keyboard("{Enter}");
    const menu = await screen.findByRole("menu", { name: "More for Deploys" });
    await waitFor(() => expect(menu).toContainElement(focused()));
    await user.keyboard("{ArrowDown}{ArrowRight}");
    await waitFor(() =>
      expect(screen.getByRole("menuitemradio", { name: "Small" })).toHaveFocus()
    );
    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");
  }

  it("marks the More button as the opener of a menu, and says when that menu is open", async () => {
    showEditable(async () => new Response(null, { status: 204 }));
    const user = userEvent.setup();

    const more = await screen.findByRole(
      "button",
      { name: "More for Deploys" },
      { timeout: 5000 }
    );
    expect(more).toHaveAttribute("aria-haspopup", "menu");
    expect(more).toHaveAttribute("aria-expanded", "false");

    await user.click(more);
    await screen.findByRole("menu", { name: "More for Deploys" });

    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "More for Deploys" })
      ).toHaveAttribute("aria-expanded", "true")
    );
  }, 20_000);

  it("keeps the cell and the focus on its More button while a resize saves, fails and the board is put back", async () => {
    let refuse: (answer: Response) => void = () => undefined;
    const refused = new Promise<Response>((resolve) => {
      refuse = resolve;
    });
    const puts = showEditable(() => refused);
    const user = userEvent.setup();
    const more = await screen.findByRole(
      "button",
      { name: "More for Deploys" },
      { timeout: 5000 }
    );
    const item = more.closest("[data-fx-grid-item]");
    const placed = item?.getAttribute("style");

    await pickFullWidth(user);
    await waitFor(() => expect(puts).toHaveLength(1));
    await waitFor(() => expect(item?.getAttribute("style")).not.toBe(placed), {
      timeout: 5000,
    });
    expect(more).toHaveFocus();

    refuse(new Response(JSON.stringify({}), { status: 500 }));

    await waitFor(() => expect(item?.getAttribute("style")).toBe(placed), {
      timeout: 5000,
    });
    expect(screen.getByRole("button", { name: "More for Deploys" })).toBe(more);
    expect(more).toHaveFocus();
  }, 20_000);

  it("leaves the focus where the viewer moved it when another board opens after a resize", async () => {
    const stored = new Map([
      ["board-m", readOf(["w1"])],
      ["board-n", readOf(["w2"])],
    ]);
    fetchWithAuth.mockImplementation(
      async (url: string, init?: RequestInit) => {
        const board = [...stored.keys()].find((id) => url.endsWith(`/${id}`));
        if (init?.method === "PUT" && board) {
          const sent = JSON.parse(String(init.body)) as {
            body: DashboardRead["body"];
          };
          stored.set(board, { ...stored.get(board)!, body: sent.body });
          return new Response(null, { status: 204 });
        }
        const body = board
          ? stored.get(board)
          : url.endsWith("/dependents")
            ? { holders: [], hidden: 0 }
            : { items: WIDGETS };
        return new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        });
      }
    );
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false, staleTime: 60 * 60_000 },
        mutations: { retry: false },
      },
    });
    for (const [id, read] of stored)
      client.setQueryData(dashboardReadQuery(id).queryKey, read);
    function Page({ id }: { id: string }) {
      const { data } = useQuery(dashboardReadQuery(id));
      return data ? (
        <FrontxBoard id={id} read={data} range={undefined} />
      ) : null;
    }
    const view = render(
      <QueryClientProvider client={client}>
        <Page id="board-m" />
      </QueryClientProvider>
    );
    const user = userEvent.setup();
    const more = await screen.findByRole(
      "button",
      { name: "More for Deploys" },
      { timeout: 5000 }
    );
    const item = more.closest("[data-fx-grid-item]");
    const placed = item?.getAttribute("style");
    await pickFullWidth(user);
    await waitFor(() => expect(item?.getAttribute("style")).not.toBe(placed), {
      timeout: 5000,
    });
    const elsewhere = document.createElement("button");
    document.body.append(elsewhere);
    elsewhere.focus();

    view.rerender(
      <QueryClientProvider client={client}>
        <Page id="board-n" />
      </QueryClientProvider>
    );

    expect(
      await screen.findByRole(
        "button",
        { name: "More for Lead time" },
        { timeout: 5000 }
      )
    ).toBeInTheDocument();
    expect(elsewhere).toHaveFocus();
    elsewhere.remove();
  }, 20_000);

  it("resizes a widget by keyboard from the More button in its cell, and gives the focus back to that button", async () => {
    const read = readOf(["w1"]);
    let stored = read.body;
    const puts: unknown[] = [];
    fetchWithAuth.mockImplementation(
      async (url: string, init?: RequestInit) => {
        if (init?.method === "PUT") {
          const sent = JSON.parse(String(init.body)) as {
            body: DashboardRead["body"];
          };
          puts.push(sent);
          stored = sent.body;
          return new Response(null, { status: 204 });
        }
        const body = url.endsWith("/board-k")
          ? { name: "Board", body: stored, access: "owner" }
          : url.endsWith("/dependents")
            ? { holders: [], hidden: 0 }
            : { items: WIDGETS };
        return new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        });
      }
    );
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false },
        mutations: { retry: false },
      },
    });
    client.setQueryData(dashboardReadQuery("board-k").queryKey, read);
    function Page() {
      const { data } = useQuery(dashboardReadQuery("board-k"));
      return data ? (
        <FrontxBoard id="board-k" read={data} range={undefined} />
      ) : null;
    }
    render(
      <QueryClientProvider client={client}>
        <Page />
      </QueryClientProvider>
    );
    const user = userEvent.setup();

    const more = await screen.findByRole(
      "button",
      { name: "More for Deploys" },
      { timeout: 5000 }
    );
    more.focus();
    await user.keyboard("{Enter}");
    const menu = await screen.findByRole("menu", { name: "More for Deploys" });
    await waitFor(() => expect(menu).toContainElement(focused()));
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("menuitem", { name: "Size" })).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    await waitFor(() =>
      expect(screen.getByRole("menuitemradio", { name: "Small" })).toHaveFocus()
    );
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(
      screen.getByRole("menuitemradio", { name: "Full width" })
    ).toHaveFocus();
    await user.keyboard("{Enter}");

    await waitFor(() =>
      expect(puts).toEqual([
        {
          name: "Board",
          body: { title: "Board", items: [{ widget: "w1", size: "large" }] },
        },
      ])
    );
    await waitFor(
      () =>
        expect(
          screen.getByRole("button", { name: "More for Deploys" })
        ).toHaveFocus(),
      { timeout: 5000 }
    );
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  }, 20_000);
});

const focused = () => document.activeElement as HTMLElement | null;
