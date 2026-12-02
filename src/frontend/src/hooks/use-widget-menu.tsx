import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Ellipsis } from "lucide-react";
import type { CellAction } from "@gears-frontx/frontx-dashboard-root";
import { toast } from "@gears-frontx/ui-kit";

import type {
  DashboardRead,
  DashboardWidget,
  Dependents,
  WidgetSize,
} from "@/api/custom-client";
import { refusal } from "@/components/custom/refusal";
import {
  WidgetMenu,
  type WidgetMenuTarget,
} from "@/components/custom/widget-menu";
import { runOptions } from "@/lib/custom/board-range";
import {
  chartChoices,
  chartKind,
  type ChartChoice,
} from "@/lib/custom/chart-types";
import { dashboardItems } from "@/lib/custom/dashboard-items";
import { DEFAULT_SIZE, resized } from "@/lib/custom/widget-size";
import {
  dashboardWidgetResultQuery,
  dependentsQuery,
  useStoreDashboardBody,
  useStoreDashboardWidget,
} from "@/queries/custom";
import { queryClient } from "@/query-client";

const RESIZE_FAILED = "The widget could not be resized.";
const RETYPE_FAILED = "The chart type could not be changed.";

export function useWidgetMenu(
  id: string,
  read: DashboardRead,
  range: string | undefined
) {
  const storeBody = useStoreDashboardBody(id);
  const storeWidget = useStoreDashboardWidget(id);
  const [shown, setShown] = useState<{
    target: WidgetMenuTarget;
    open: boolean;
  }>();
  const refocus = useRef<{ place: number; from: HTMLElement }>(undefined);
  const widget = shown?.target.widget;
  const charts = widget
    ? chartChoices(widget.body, columnsOf(id, widget, range))
    : [];
  const holders = useQuery({
    ...dependentsQuery("widgets", widget?.id ?? ""),
    enabled: shown?.open === true && charts.length > 0,
  });

  const action = (drawn: DashboardWidget, place: number) =>
    moreAction(
      drawn.body.title ?? drawn.name,
      (button) => {
        const pending = refocus.current;
        if (pending?.place !== place || pending.from === button) return;
        refocus.current = undefined;
        button.focus();
      },
      (anchor) =>
        setShown({
          target: {
            widget: drawn,
            title: drawn.body.title ?? drawn.name,
            place,
            anchor,
            at: anchor.getBoundingClientRect(),
          },
          open: true,
        })
    );

  if (!shown) return { action, menu: null };

  const { target } = shown;
  const size = sizeAt(read, target.place);
  const chart = chartKind(target.widget.body);
  // INVARIANT: the board reloads its cells after a change, so the new More button at this place takes the focus.
  const keepFocus = () => {
    refocus.current = { place: target.place, from: target.anchor };
  };

  const resize = (next: WidgetSize) => {
    if (next === size) return;
    keepFocus();
    storeBody.mutate(
      { name: read.name, body: resized(read.body, target.place, next) },
      { onError: (error) => failed(error, RESIZE_FAILED) }
    );
  };

  const retype = (choice: ChartChoice) => {
    if (choice.kind === chart) return;
    keepFocus();
    storeWidget.mutate(
      { id: target.widget.id, name: target.widget.name, body: choice.body },
      { onError: (error) => failed(error, RETYPE_FAILED) }
    );
  };

  const menu = (
    <WidgetMenu
      target={target}
      open={shown.open}
      size={size}
      charts={charts}
      chart={chart}
      otherBoards={holders.data && otherBoards(holders.data, id)}
      onOpenChange={(open) => setShown({ target, open })}
      onResize={resize}
      onChart={retype}
    />
  );

  return { action, menu };
}

function moreAction(
  title: string,
  onMount: (button: HTMLElement) => void,
  onOpen: (anchor: HTMLElement) => void
): CellAction {
  let button: HTMLElement | null = null;

  return {
    label: `More for ${title}`,
    icon: (
      <Ellipsis
        ref={(icon) => {
          button = icon?.closest("button") ?? null;
          if (button) onMount(button);
        }}
      />
    ),
    onSelect: () => {
      if (button) onOpen(button);
    },
  };
}

function sizeAt(read: DashboardRead, place: number): WidgetSize {
  const item = dashboardItems(read.body)[place];
  return item && "widget" in item ? (item.size ?? DEFAULT_SIZE) : DEFAULT_SIZE;
}

function columnsOf(
  dashboard: string,
  widget: DashboardWidget,
  range: string | undefined
): string[] {
  const { queryKey } = dashboardWidgetResultQuery(
    dashboard,
    widget.id,
    runOptions(widget, range)
  );
  return queryClient.getQueryData(queryKey)?.columns ?? [];
}

function otherBoards({ holders, hidden }: Dependents, board: string): number {
  const seen = holders.filter(
    (holder) => holder.kind === "dashboards" && holder.id !== board
  );
  return seen.length + hidden;
}

function failed(error: unknown, fallback: string): void {
  toast.add({ type: "error", title: refusal(error, fallback) });
}
