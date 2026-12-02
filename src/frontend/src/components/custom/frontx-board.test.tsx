import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import * as Sentry from "@sentry/react";
import { toast } from "@gears-frontx/ui-kit";
import type {
  CellAction,
  CellActionTarget,
  CellFailureReport,
  DashboardHost,
  FrameTexts,
} from "@gears-frontx/frontx-dashboard-root";
import type {
  Dashboard as FrontxDashboard,
  DashboardRequest,
} from "@gears-frontx/frontx-dashboard-root/contract";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  dashboardWidgetPath,
  type DashboardRead,
  type DashboardWidget,
  type Dependents,
} from "@/api/custom-client";
import FrontxBoard from "@/components/custom/frontx-board";
import { dashboardReadQuery } from "@/queries/custom";
import { queryClient } from "@/query-client";
import { wrapper } from "@/test/alerts";
import { toastsOf } from "@/test/toast";

vi.mock("@gears-frontx/ui-kit", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@gears-frontx/ui-kit")>()),
  toast: { add: vi.fn() },
}));

const fx = vi.hoisted(() => ({
  hosts: [] as DashboardHost[],
  onFailure: undefined as ((failure: CellFailureReport) => void) | undefined,
  cellActions: undefined as
    ((target: CellActionTarget) => readonly CellAction[]) | undefined,
  texts: undefined as { frame?: Partial<FrameTexts> } | undefined,
  parts: [{ types: [{ $id: "part" }], instances: [] }],
}));

const role = vi.hoisted(() => ({ isAdmin: true }));
vi.mock("@/queries/identity-me", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/queries/identity-me")>()),
  useIsAdmin: () => ({
    isAdmin: role.isAdmin,
    isPending: false,
    isError: false,
    retry: () => {},
  }),
}));

vi.mock("@sentry/react", () => ({ captureMessage: vi.fn() }));

vi.mock("@gears-frontx/frontx-dashboard-root", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("@gears-frontx/frontx-dashboard-root")
  >()),
  DashboardRoot: class {
    constructor({
      host,
      onFailure,
    }: {
      host: DashboardHost;
      onFailure: (failure: CellFailureReport) => void;
    }) {
      fx.hosts.push(host);
      fx.onFailure = onFailure;
    }
    reload() {}
  },
  Dashboard: (props: {
    dashboardId: string;
    theme: string;
    variables: Record<string, string>;
    overlayContainer: HTMLElement;
    cellActions?: (target: CellActionTarget) => readonly CellAction[];
    texts?: { frame?: Partial<FrameTexts> };
  }) => {
    fx.cellActions = props.cellActions;
    fx.texts = props.texts;
    return (
      <div
        data-testid="frontx-dashboard"
        data-dashboard={props.dashboardId}
        data-theme={props.theme}
        data-range={props.variables.range ?? ""}
        data-overlay={props.overlayContainer === document.body ? "body" : ""}
      />
    );
  },
  loadWidgetParts: vi.fn(async () => fx.parts),
}));

const fetchWithAuth = vi.hoisted(() => vi.fn());
vi.mock("@/api/fetch-with-auth", () => ({ fetchWithAuth }));

const WIDGETS: DashboardWidget[] = [
  {
    id: "w1",
    name: "Deploys",
    body: { type: "line", metric: "m", x: "bucket", y: "deploys" },
    clock: { field: "day", from: "metric" },
  },
];

const READ: DashboardRead = {
  name: "Board",
  body: { title: "Board", items: [{ widget: "w1" }], time_ranges: ["P7D"] },
  tags: [],
  ownerPersonId: null,
  ownerName: null,
  access: "viewer",
  visibility: null,
  folders: [],
  carries: false,
};

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

beforeEach(() => {
  fetchWithAuth.mockReset();
  fetchWithAuth.mockImplementation(async (_url: string, init?: RequestInit) =>
    init?.method === "POST"
      ? json({ columns: ["bucket", "deploys"], rows: [["2026-10-01", 3]] })
      : json({ items: WIDGETS })
  );
});

afterEach(() => {
  delete document.documentElement.dataset.theme;
  queryClient.clear();
  role.isAdmin = true;
  vi.mocked(Sentry.captureMessage).mockClear();
  vi.mocked(toast.add).mockClear();
});

const runPath = (board: string) => `${dashboardWidgetPath(board, "w1")}/run`;

const runs = () =>
  fetchWithAuth.mock.calls.filter(([, init]) => init?.method === "POST");

async function hostOf(
  board: string,
  read = READ,
  range?: string
): Promise<DashboardHost> {
  render(<FrontxBoard id={board} read={read} range={range} />, {
    wrapper,
  });
  await screen.findByTestId("frontx-dashboard");
  return fx.hosts.at(-1)!;
}

const WITH_PROSE: DashboardRead = {
  ...READ,
  body: {
    title: "Board",
    items: [{ heading: "Delivery" }, { text: "Some words" }, { widget: "w1" }],
  },
};

// WORKAROUND: FrontX types a served instance loosely, and the board puts its dashboard first.
async function shownDashboard(host: DashboardHost): Promise<FrontxDashboard> {
  const answer = await host.loadFile(new AbortController().signal);
  const [file] = [answer].flat();
  return file.instances[0] as unknown as FrontxDashboard;
}

function actionsOf(
  dashboard: FrontxDashboard,
  widgetId: string,
  role: CellActionTarget["role"] = "cell"
): readonly CellAction[] {
  return fx.cellActions?.({ dashboardId: dashboard.id, widgetId, role }) ?? [];
}

// WORKAROUND: the React Compiler keeps a FrontX cell's actions until cellActions changes. The mocked Dashboard is not compiled, so this helper keeps them the same way.
const held = new WeakMap<object, Map<string, readonly CellAction[]>>();

function heldLabelsOf(
  dashboard: FrontxDashboard,
  widgetId: string,
  role: CellActionTarget["role"] = "cell"
): string[] {
  const ask = fx.cellActions;
  if (!ask) return [];
  const byTarget = held.get(ask) ?? new Map<string, readonly CellAction[]>();
  held.set(ask, byTarget);
  const target = `${role} ${widgetId}`;
  if (!byTarget.has(target)) {
    byTarget.set(target, ask({ dashboardId: dashboard.id, widgetId, role }));
  }
  return byTarget.get(target)!.map((action) => action.label);
}

describe("FrontxBoard", () => {
  it("draws the board with the page theme and the selected range, and follows a theme switch", async () => {
    render(<FrontxBoard id="board-b" read={READ} range="P7D" />, { wrapper });

    const dashboard = await screen.findByTestId("frontx-dashboard");
    expect(dashboard).toHaveAttribute("data-theme", "light");
    expect(dashboard).toHaveAttribute("data-range", "P7D");
    expect(dashboard).toHaveAttribute("data-overlay", "body");
    expect(dashboard.dataset.dashboard).toMatch(
      /^gts\.frontx\.dashboard\.dashboard\.dashboard\.v1~/
    );

    document.documentElement.dataset.theme = "dark";
    await waitFor(() =>
      expect(dashboard).toHaveAttribute("data-theme", "dark")
    );
  });

  it("answers a widget run with each column's position, its distinct values and the rows a table shows", async () => {
    const host = await hostOf("board-d");

    const answer = await host.request(
      {
        method: "POST",
        path: runPath("board-d"),
        body: { bucket: true, range: "P7D" },
      },
      new AbortController().signal
    );

    expect(runs()).toEqual([
      [
        runPath("board-d"),
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ bucket: true, range: "P7D" }),
        },
      ],
    ]);
    expect(answer).toEqual({
      columns: ["bucket", "deploys"],
      rows: [["2026-10-01", 3]],
      at: { bucket: 0, deploys: 1 },
      distinct: { bucket: ["2026-10-01"], deploys: [3] },
      seriesGrid: [],
      shownRows: [[{ text: "1 Oct 2026", value: "2026-10-01" }, 3]],
    });
  });

  it("answers a run the page already holds without running it again", async () => {
    const host = await hostOf("board-h");
    const request = {
      method: "POST" as const,
      path: runPath("board-h"),
      body: { bucket: true, range: "P7D" },
    };

    const first = await host.request(request, new AbortController().signal);
    const again = await host.request(request, new AbortController().signal);
    await host.request(
      { ...request, body: { bucket: true, range: "P30D" } },
      new AbortController().signal
    );

    expect(again).toEqual(first);
    expect(runs()).toHaveLength(2);
  });

  it("runs a widget without a body when the board has no periods", async () => {
    const host = await hostOf("board-p");

    await host.request(
      { method: "POST", path: runPath("board-p") },
      new AbortController().signal
    );

    expect(runs()).toEqual([[runPath("board-p"), { method: "POST" }]]);
  });

  it("refuses a run that the shown board does not hold", async () => {
    const host = await hostOf("board-r");

    await expect(
      host.request(
        { method: "POST", path: runPath("another-board") },
        new AbortController().signal
      )
    ).rejects.toThrow();
    expect(runs()).toEqual([]);
  });

  it("serves the board file followed by the widget parts", async () => {
    render(<FrontxBoard id="board-e" read={READ} range={undefined} />, {
      wrapper,
    });
    await screen.findByTestId("frontx-dashboard");
    const host = fx.hosts.at(-1)!;

    const file = await host.loadFile(new AbortController().signal);

    expect(file).toEqual([
      { types: [], instances: [expect.objectContaining({ title: "Board" })] },
      ...fx.parts,
    ]);
  });

  it("runs a refused widget once more, and then rejects", async () => {
    const host = await hostOf("board-f");
    fetchWithAuth.mockImplementation(
      async (_url: string, init?: RequestInit) =>
        init?.method === "POST"
          ? json({ detail: "busy" }, 429)
          : json({ items: WIDGETS })
    );

    await expect(
      host.request(
        { method: "POST", path: runPath("board-f") },
        new AbortController().signal
      )
    ).rejects.toMatchObject({ status: 429 });
    expect(runs()).toHaveLength(2);
  });

  it("answers a run that succeeds on its second try", async () => {
    const host = await hostOf("board-s");
    fetchWithAuth.mockResolvedValueOnce(json({ detail: "down" }, 500));

    await expect(
      host.request(
        { method: "POST", path: runPath("board-s") },
        new AbortController().signal
      )
    ).resolves.toMatchObject({ rows: [["2026-10-01", 3]] });
    expect(runs()).toHaveLength(2);
  });

  it("gives an admin a Details action with the table icon on a widget cell and its larger view, which opens the widget's drilldown", async () => {
    const dashboard = await shownDashboard(await hostOf("board-a", WITH_PROSE));
    const [, , cell] = dashboard.layout.cells;

    const onCell = actionsOf(dashboard, cell.widget.id);
    const onLarger = actionsOf(dashboard, cell.larger_view!.id, "larger_view");

    expect(onCell.map((action) => action.label)).toEqual(["Details"]);
    expect(onLarger.map((action) => action.label)).toEqual(["Details"]);
    const icons = render(
      <>
        {onCell[0].icon}
        {onLarger[0].icon}
      </>
    ).container;
    expect(icons.querySelectorAll(".lucide-table-2")).toHaveLength(2);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    act(() => onLarger[0].onSelect());
    expect(
      await screen.findByRole("dialog", { name: "Deploys" })
    ).toBeInTheDocument();
  });

  it("hides Details on a widget cell and its larger view while the warehouse refuses its run as busy, and shows it again when the run starts once more", async () => {
    const host = await hostOf("board-b", READ, "P7D");
    const dashboard = await shownDashboard(host);
    const [cell] = dashboard.layout.cells;
    const larger = cell.larger_view!.id;
    const { request } = cell.widget.data as { request: DashboardRequest };
    const run = () =>
      host.request(
        { ...request, body: { ...(request.body as object), range: "P7D" } },
        new AbortController().signal
      );
    expect(heldLabelsOf(dashboard, cell.widget.id)).toEqual(["Details"]);
    expect(heldLabelsOf(dashboard, larger, "larger_view")).toEqual(["Details"]);
    fetchWithAuth.mockImplementation(
      async (_url: string, init?: RequestInit) =>
        init?.method === "POST"
          ? json({ detail: "busy" }, 429)
          : json({ items: WIDGETS })
    );

    await expect(run()).rejects.toMatchObject({ status: 429 });
    await waitFor(() =>
      expect(heldLabelsOf(dashboard, cell.widget.id)).toEqual([])
    );
    expect(heldLabelsOf(dashboard, larger, "larger_view")).toEqual([]);

    fetchWithAuth.mockImplementation(
      async (_url: string, init?: RequestInit) =>
        init?.method === "POST"
          ? json({ columns: ["bucket", "deploys"], rows: [["2026-10-01", 3]] })
          : json({ items: WIDGETS })
    );
    const retried = run();
    await waitFor(() =>
      expect(heldLabelsOf(dashboard, cell.widget.id)).toEqual(["Details"])
    );
    await retried;
    expect(heldLabelsOf(dashboard, cell.widget.id)).toEqual(["Details"]);
    expect(heldLabelsOf(dashboard, larger, "larger_view")).toEqual(["Details"]);
  });

  it("keeps Details on a widget cell whose run failed for another reason", async () => {
    const host = await hostOf("board-e");
    const dashboard = await shownDashboard(host);
    const [cell] = dashboard.layout.cells;
    fetchWithAuth.mockImplementation(
      async (_url: string, init?: RequestInit) =>
        init?.method === "POST"
          ? json({ detail: "down" }, 500)
          : json({ items: WIDGETS })
    );

    await expect(
      host.request(
        { method: "POST", path: runPath("board-e") },
        new AbortController().signal
      )
    ).rejects.toMatchObject({ status: 500 });
    expect(
      actionsOf(dashboard, cell.widget.id).map((action) => action.label)
    ).toEqual(["Details"]);
  });

  it.each([
    [true, "The metric could not be run."],
    [false, undefined],
  ])(
    "shows the current renderer's text for each failure kind, for an admin %s",
    async (admin, request) => {
      role.isAdmin = admin;
      await hostOf(`board-texts-${admin}`);

      expect(fx.texts?.frame?.cannotBeShown).toBe(
        "This widget couldn't be loaded."
      );
      expect(fx.texts?.frame?.cannotBeShownFor).toEqual({
        ...(request ? { request } : {}),
        transform: "Couldn't draw this widget.",
        data: "Couldn't draw this widget.",
        render_widget: "Couldn't draw this widget.",
      });
    }
  );

  it("gives no action on a heading or a text cell", async () => {
    const dashboard = await shownDashboard(await hostOf("board-t", WITH_PROSE));
    const [heading, text] = dashboard.layout.cells;

    expect(actionsOf(dashboard, heading.widget.id)).toEqual([]);
    expect(actionsOf(dashboard, text.widget.id)).toEqual([]);
  });

  it("gives a viewer who is not an admin no action on a widget cell", async () => {
    role.isAdmin = false;
    const dashboard = await shownDashboard(await hostOf("board-v"));
    const [cell] = dashboard.layout.cells;

    expect(actionsOf(dashboard, cell.widget.id)).toEqual([]);
    expect(actionsOf(dashboard, cell.larger_view!.id, "larger_view")).toEqual(
      []
    );
  });

  it("reports a failed cell once with its kind, role, widget type and Insight ids, and without its message", async () => {
    const dashboard = await shownDashboard(await hostOf("board-x"));
    const [cell] = dashboard.layout.cells;
    const failure = {
      widgetType: "frontx.dashboard.widget.cartesian_chart.v1~",
      role: "larger_view",
      reason: { kind: "transform", message: "No such key: alice@example.com" },
    } as const;

    fx.onFailure!({
      ...failure,
      dashboardId: dashboard.id,
      widgetId: cell.larger_view!.id,
    });
    fx.onFailure!({
      ...failure,
      dashboardId: "gts.frontx.dashboard.dashboard.dashboard.v1~another",
      widgetId: "another-widget",
    });

    const reports = vi.mocked(Sentry.captureMessage).mock.calls;
    expect(reports).toEqual([
      [
        `A FrontX dashboard cell failed: ${cell.larger_view!.id}`,
        {
          level: "error",
          fingerprint: ["frontx-cell-failure", "transform"],
          tags: {
            "frontx.failure_kind": "transform",
            "frontx.role": "larger_view",
            "frontx.widget_type": failure.widgetType,
            "insight.dashboard_id": "board-x",
            "insight.widget_id": "w1",
          },
        },
      ],
      [
        "A FrontX dashboard cell failed: another-widget",
        {
          level: "error",
          fingerprint: ["frontx-cell-failure", "transform"],
          tags: {
            "frontx.failure_kind": "transform",
            "frontx.role": "larger_view",
            "frontx.widget_type": failure.widgetType,
          },
        },
      ],
    ]);
    expect(JSON.stringify(reports)).not.toContain("alice@example.com");
  });

  it("says so when the widgets do not load", async () => {
    fetchWithAuth.mockResolvedValue(json({ detail: "nope" }, 500));
    render(<FrontxBoard id="board-g" read={READ} range={undefined} />, {
      wrapper,
    });

    expect(
      await screen.findByRole("status", { name: "nope" })
    ).toBeInTheDocument();
    expect(screen.queryByTestId("frontx-dashboard")).not.toBeInTheDocument();
  });
});

describe("FrontxBoard widget menu", () => {
  const EDITED: DashboardRead = {
    ...READ,
    access: "editor",
    body: {
      title: "Board",
      items: [
        { heading: "Delivery" },
        { widget: "w1" },
        { widget: "w1", size: "large" },
      ],
      time_ranges: ["P7D", "P30D"],
      default_range: "P30D",
    },
  };

  function serving(
    read: DashboardRead,
    answerPut: () => Response,
    {
      widgets = WIDGETS,
      dependents = { holders: [], hidden: 0 },
    }: { widgets?: DashboardWidget[]; dependents?: Dependents } = {}
  ) {
    let stored = read.body;
    let drawn = widgets;
    const puts: unknown[] = [];
    fetchWithAuth.mockImplementation(
      async (url: string, init?: RequestInit) => {
        if (init?.method === "PUT") {
          const sent = JSON.parse(String(init.body)) as {
            body: DashboardRead["body"] & DashboardWidget["body"];
          };
          puts.push(sent);
          const answer = answerPut();
          if (!answer.ok) return answer;
          if (url.includes("/widgets/")) {
            drawn = drawn.map((one) =>
              url.endsWith(`/${one.id}`) ? { ...one, body: sent.body } : one
            );
          } else {
            stored = sent.body;
          }
          return answer;
        }
        if (init?.method === "POST") {
          return json({ columns: ["bucket", "deploys"], rows: [] });
        }
        if (url.endsWith("/widgets")) return json({ items: drawn });
        if (url.endsWith("/dependents")) return json(dependents);
        return json({
          name: read.name,
          body: stored,
          access: read.access,
          owner_person_id: null,
        });
      }
    );
    return puts;
  }

  async function showPage(id: string, read: DashboardRead) {
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false },
        mutations: { retry: false },
      },
    });
    client.setQueryData(dashboardReadQuery(id).queryKey, read);
    function Page() {
      const { data } = useQuery(dashboardReadQuery(id));
      return data ? <FrontxBoard id={id} read={data} range="P30D" /> : null;
    }
    render(
      <QueryClientProvider client={client}>
        <Page />
      </QueryClientProvider>
    );
    await screen.findByTestId("frontx-dashboard");
    return fx.hosts.at(-1)!;
  }

  async function openSubmenu(action: CellAction, submenu: string) {
    const user = userEvent.setup();
    render(
      <button type="button" aria-label={action.label} onClick={action.onSelect}>
        {action.icon}
      </button>
    );
    screen.getByRole("button", { name: action.label }).focus();
    await user.keyboard("{Enter}");
    const menu = await screen.findByRole("menu", { name: action.label });
    await waitFor(() => expect(menu).toContainElement(focused()));
    await arrowDownTo(user, "menuitem", submenu);
    await user.keyboard("{ArrowRight}");
    return user;
  }

  async function choose(action: CellAction, submenu: string, option: string) {
    const user = await openSubmenu(action, submenu);
    await waitFor(() =>
      expect(focused()).toHaveAttribute("role", "menuitemradio")
    );
    await arrowDownTo(user, "menuitemradio", option);
    await user.keyboard("{Enter}");
  }

  async function arrowDownTo(
    user: ReturnType<typeof userEvent.setup>,
    role: "menuitem" | "menuitemradio",
    name: string
  ) {
    for (let step = 0; step < 12; step += 1) {
      if (focused() === screen.getByRole(role, { name })) return;
      await user.keyboard("{ArrowDown}");
    }
    expect(screen.getByRole(role, { name })).toHaveFocus();
  }

  const chooseSize = (action: CellAction, size: string) =>
    choose(action, "Size", size);

  const focused = () => document.activeElement as HTMLElement | null;

  const moreOf = (dashboard: FrontxDashboard, widgetId: string) =>
    actionsOf(dashboard, widgetId).find((action) =>
      action.label.startsWith("More")
    )!;

  it.each([
    ["owner", false, ["More for Deploys"]],
    ["editor", false, ["More for Deploys"]],
    ["ownerless", true, ["Details", "More for Deploys"]],
    ["viewer", true, ["Details"]],
    ["viewer", false, []],
  ] as const)(
    "gives a widget cell on a board the person reaches as %s, admin %s, the actions %j, and its larger view no More",
    async (access, admin, labels) => {
      role.isAdmin = admin;
      const dashboard = await shownDashboard(
        await hostOf(`board-menu-${access}-${admin}`, { ...READ, access })
      );
      const [cell] = dashboard.layout.cells;

      expect(
        actionsOf(dashboard, cell.widget.id).map((action) => action.label)
      ).toEqual(labels);
      expect(
        actionsOf(dashboard, cell.larger_view!.id, "larger_view").map(
          (action) => action.label
        )
      ).toEqual(admin ? ["Details"] : []);
    }
  );

  it("resizes one widget from its More menu by keyboard, saves only that item's size, and redraws the board in place", async () => {
    role.isAdmin = false;
    const puts = serving(EDITED, () => new Response(null, { status: 204 }));
    const host = await showPage("board-resize", EDITED);
    const before = await shownDashboard(host);
    const [, first, second] = before.layout.cells;

    await chooseSize(moreOf(before, first.widget.id), "Small");

    await waitFor(() =>
      expect(puts).toEqual([
        {
          name: "Board",
          body: {
            title: "Board",
            items: [
              { heading: "Delivery" },
              { widget: "w1", size: "small" },
              { widget: "w1", size: "large" },
            ],
            time_ranges: ["P7D", "P30D"],
            default_range: "P30D",
          },
        },
      ])
    );
    const after = await shownDashboard(host);
    expect(after.layout.cells[1]).toMatchObject({
      size: "small",
      widget: { id: first.widget.id },
    });
    expect(after.layout.cells[2]).toMatchObject({
      size: "large",
      widget: { id: second.widget.id },
    });
    expect(toast.add).not.toHaveBeenCalled();
  });

  it("marks the widget's current size in the menu", async () => {
    role.isAdmin = false;
    serving(EDITED, () => new Response(null, { status: 204 }));
    const host = await showPage("board-current", EDITED);
    const dashboard = await shownDashboard(host);
    const [, , large] = dashboard.layout.cells;
    const user = userEvent.setup();
    const more = moreOf(dashboard, large.widget.id);

    render(
      <button type="button" aria-label={more.label} onClick={more.onSelect}>
        {more.icon}
      </button>
    );
    await user.click(screen.getByRole("button", { name: more.label }));
    await user.click(await screen.findByRole("menuitem", { name: "Size" }));

    expect(
      await screen.findByRole("menuitemradio", { name: "Full width" })
    ).toHaveAttribute("aria-checked", "true");
    expect(
      screen.getByRole("menuitemradio", { name: "Medium" })
    ).toHaveAttribute("aria-checked", "false");
  });

  it("puts the size back and says so when the save fails", async () => {
    role.isAdmin = false;
    serving(EDITED, () => json({}, 500));
    const host = await showPage("board-refused", EDITED);
    const before = await shownDashboard(host);
    const [, first] = before.layout.cells;

    await chooseSize(moreOf(before, first.widget.id), "Full width");

    await waitFor(() =>
      expect(toastsOf(vi.mocked(toast.add), "error")).toEqual([
        { type: "error", title: "The widget could not be resized." },
      ])
    );
    const after = await shownDashboard(host);
    expect(after.layout.cells[1]).toMatchObject({ size: "medium" });
  });

  const PIE =
    "gts.frontx.dashboard.widget.widget.v1~frontx.dashboard.widget.data_widget.v1~frontx.dashboard.widget.pie_chart.v1~";

  it("changes a widget's chart type by keyboard from its More menu, saves only the widget's new body, and redraws the board in place", async () => {
    role.isAdmin = false;
    const puts = serving(EDITED, () => new Response(null, { status: 204 }));
    const host = await showPage("board-chart", EDITED);
    const before = await shownDashboard(host);
    const [, first] = before.layout.cells;

    await choose(moreOf(before, first.widget.id), "Chart type", "Pie");

    await waitFor(() =>
      expect(puts).toEqual([
        {
          name: "Deploys",
          body: { type: "pie", metric: "m", label: "bucket", value: "deploys" },
        },
      ])
    );
    expect(
      fetchWithAuth.mock.calls.find(([, init]) => init?.method === "PUT")?.[0]
    ).toMatch(/\/widgets\/w1$/);
    await waitFor(async () => {
      const after = await shownDashboard(host);
      expect(
        after.layout.cells
          .slice(1)
          .map((cell) => cell.widget.id.startsWith(PIE))
      ).toEqual([true, true]);
    });
    expect(toast.add).not.toHaveBeenCalled();
  });

  it("offers only the chart types the widget's columns fit, marks its own, and says which other boards the change reaches", async () => {
    role.isAdmin = false;
    serving(EDITED, () => new Response(null, { status: 204 }), {
      dependents: {
        holders: [
          { kind: "dashboards", id: "board-reach", name: "Board" },
          { kind: "dashboards", id: "other", name: "Other" },
        ],
        hidden: 1,
      },
    });
    const host = await showPage("board-reach", EDITED);
    const dashboard = await shownDashboard(host);
    const [, first] = dashboard.layout.cells;

    await openSubmenu(moreOf(dashboard, first.widget.id), "Chart type");

    expect(
      await screen.findByText("Also changes it on 2 other boards")
    ).toBeInTheDocument();
    expect(
      screen.getAllByRole("menuitemradio").map((item) => item.textContent)
    ).toEqual(["Line", "Area", "Bar", "Horizontal bar", "Pie", "Table"]);
    expect(screen.getByRole("menuitemradio", { name: "Line" })).toHaveAttribute(
      "aria-checked",
      "true"
    );
  });

  it("offers no chart type for a stat", async () => {
    role.isAdmin = false;
    const stat: DashboardWidget = {
      id: "w1",
      name: "Deploys",
      body: { type: "stat", metric: "m", value: "deploys" },
    };
    serving(EDITED, () => new Response(null, { status: 204 }), {
      widgets: [stat],
    });
    const host = await showPage("board-stat", EDITED);
    const dashboard = await shownDashboard(host);
    const [, first] = dashboard.layout.cells;

    await openSubmenu(moreOf(dashboard, first.widget.id), "Size");

    expect(
      screen.queryByRole("menuitem", { name: "Chart type" })
    ).not.toBeInTheDocument();
  });

  it("puts the chart type back and says so when the save fails", async () => {
    role.isAdmin = false;
    serving(EDITED, () => json({}, 500));
    const host = await showPage("board-chart-refused", EDITED);
    const before = await shownDashboard(host);
    const [, first] = before.layout.cells;

    await choose(moreOf(before, first.widget.id), "Chart type", "Bar");

    await waitFor(() =>
      expect(toastsOf(vi.mocked(toast.add), "error")).toEqual([
        { type: "error", title: "The chart type could not be changed." },
      ])
    );
    const after = await shownDashboard(host);
    expect(after.layout.cells[1].widget.id).toBe(first.widget.id);
  });
});

describe("FrontxBoard compared stat", () => {
  const STAT: DashboardWidget = {
    id: "w1",
    name: "Deploys",
    body: { type: "stat", metric: "m", value: "n", compare: {} },
    clock: { field: "day", from: "metric" },
  };
  const STAT_READ: DashboardRead = {
    ...READ,
    body: { title: "Board", items: [{ widget: "w1" }], time_ranges: ["P30D"] },
  };

  function answering(previous: (body: { previous?: boolean }) => Response) {
    fetchWithAuth.mockImplementation(
      async (_url: string, init?: RequestInit) => {
        if (init?.method !== "POST") return json({ items: [STAT] });

        const body = JSON.parse(String(init.body ?? "{}")) as {
          previous?: boolean;
        };
        return body.previous
          ? previous(body)
          : json({ columns: ["n"], rows: [[125]] });
      }
    );
  }

  const ask = (host: DashboardHost, board: string, range: string) =>
    host.request(
      {
        method: "POST",
        path: runPath(board),
        body: { bucket: false, range },
      },
      new AbortController().signal
    ) as Promise<{ previous?: unknown }>;

  it("runs the previous period beside the run over a bounded range, and answers both", async () => {
    answering(() => json({ columns: ["n"], rows: [[100]] }));
    const host = await hostOf("board-c1", STAT_READ, "P30D");

    const answer = await ask(host, "board-c1", "P30D");

    expect(runs().map(([, init]) => JSON.parse(String(init.body)))).toEqual([
      { bucket: false, range: "P30D" },
      { bucket: false, range: "P30D", previous: true },
    ]);
    expect(answer).toMatchObject({
      rows: [[125]],
      previous: { columns: ["n"], rows: [[100]], at: { n: 0 } },
    });
  });

  it("runs no previous period over all time", async () => {
    answering(() => json({ columns: ["n"], rows: [[100]] }));
    const host = await hostOf("board-c2", STAT_READ, "inf");

    const answer = await ask(host, "board-c2", "inf");

    expect(runs()).toHaveLength(1);
    expect(answer).not.toHaveProperty("previous");
  });

  it("answers the run without a previous period when that run fails", async () => {
    answering(() => json({ detail: "no window" }, 400));
    const host = await hostOf("board-c3", STAT_READ, "P30D");

    const answer = await ask(host, "board-c3", "P30D");

    expect(answer).toMatchObject({ rows: [[125]], previous: null });
  });
});
