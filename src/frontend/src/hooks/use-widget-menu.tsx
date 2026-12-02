import { useRef, useState } from "react";
import { Ellipsis } from "lucide-react";
import type { CellAction } from "@gears-frontx/frontx-dashboard-root";
import { toast } from "@gears-frontx/ui-kit";

import type { DashboardRead, WidgetSize } from "@/api/custom-client";
import { refusal } from "@/components/custom/refusal";
import {
  WidgetMenu,
  type WidgetMenuTarget,
} from "@/components/custom/widget-menu";
import { dashboardItems } from "@/lib/custom/dashboard-items";
import { DEFAULT_SIZE, resized } from "@/lib/custom/widget-size";
import { useStoreDashboardBody } from "@/queries/custom";

const RESIZE_FAILED = "The widget could not be resized.";

export function useWidgetMenu(id: string, read: DashboardRead) {
  const store = useStoreDashboardBody(id);
  const [shown, setShown] = useState<{
    target: WidgetMenuTarget;
    open: boolean;
  }>();
  const refocus = useRef<{ cell: string; from: HTMLElement }>(undefined);

  const action = (cell: string, title: string, place: number) =>
    moreAction(
      title,
      (button) => {
        const pending = refocus.current;
        if (pending?.cell !== cell || pending.from === button) return;
        refocus.current = undefined;
        button.focus();
      },
      (anchor) =>
        setShown({
          target: {
            cell,
            title,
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
  const resize = (next: WidgetSize) => {
    if (next === size) return;
    // INVARIANT: the board reloads its cells after a resize, so the new More button of this cell takes the focus.
    refocus.current = { cell: target.cell, from: target.anchor };
    store.mutate(
      { name: read.name, body: resized(read.body, target.place, next) },
      {
        onError: (error) =>
          toast.add({ type: "error", title: refusal(error, RESIZE_FAILED) }),
      }
    );
  };

  const menu = (
    <WidgetMenu
      target={target}
      open={shown.open}
      size={size}
      onOpenChange={(open) => setShown({ target, open })}
      onResize={resize}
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
