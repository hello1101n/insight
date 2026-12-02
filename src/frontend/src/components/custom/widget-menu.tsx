import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@gears-frontx/ui-kit";

import type { DashboardWidget, WidgetSize } from "@/api/custom-client";
import type { ChartChoice, ChartKind } from "@/lib/custom/chart-types";
import { WIDGET_SIZES } from "@/lib/custom/widget-size";

export interface WidgetMenuTarget {
  widget: DashboardWidget;
  title: string;
  place: number;
  anchor: HTMLElement;
  at: DOMRect;
}

export function WidgetMenu({
  target,
  open,
  size,
  charts,
  chart,
  otherBoards,
  onOpenChange,
  onResize,
  onChart,
}: {
  target: WidgetMenuTarget;
  open: boolean;
  size: WidgetSize;
  charts: readonly ChartChoice[];
  chart: ChartKind | undefined;
  otherBoards: number | undefined;
  onOpenChange: (open: boolean) => void;
  onResize: (size: WidgetSize) => void;
  onChart: (choice: ChartChoice) => void;
}) {
  const { left, top, width, height } = target.at;

  return (
    <DropdownMenu open={open} onOpenChange={(next) => onOpenChange(next)}>
      {/* WORKAROUND: a FrontX cell action is a plain button, so an empty trigger over that button places the menu. */}
      <DropdownMenuTrigger
        nativeButton={false}
        tabIndex={-1}
        aria-hidden
        aria-label={`More for ${target.title}`}
        render={
          <span
            className="pointer-events-none fixed"
            style={{ left, top, width, height }}
          />
        }
      />
      <DropdownMenuContent align="end" finalFocus={{ current: target.anchor }}>
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>Size</DropdownMenuSubTrigger>
          <DropdownMenuSubContent>
            <DropdownMenuRadioGroup
              value={size}
              onValueChange={(next) => {
                const picked = WIDGET_SIZES.find(
                  (option) => option.value === next
                );
                if (picked) onResize(picked.value);
              }}
            >
              {WIDGET_SIZES.map(({ value, label }) => (
                <DropdownMenuRadioItem key={value} value={value} closeOnClick>
                  {label}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        {charts.length > 0 ? (
          <DropdownMenuSub>
            <DropdownMenuSubTrigger>Chart type</DropdownMenuSubTrigger>
            <DropdownMenuSubContent>
              <DropdownMenuGroup>
                {otherBoards ? (
                  <DropdownMenuLabel>{alsoOn(otherBoards)}</DropdownMenuLabel>
                ) : null}
                <DropdownMenuRadioGroup
                  value={chart ?? ""}
                  onValueChange={(next) => {
                    const picked = charts.find((one) => one.kind === next);
                    if (picked) onChart(picked);
                  }}
                >
                  {charts.map((choice) => (
                    <DropdownMenuRadioItem
                      key={choice.kind}
                      value={choice.kind}
                      closeOnClick
                    >
                      {choice.label}
                    </DropdownMenuRadioItem>
                  ))}
                </DropdownMenuRadioGroup>
              </DropdownMenuGroup>
            </DropdownMenuSubContent>
          </DropdownMenuSub>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function alsoOn(boards: number): string {
  return `Also changes it on ${boards} other ${boards === 1 ? "board" : "boards"}`;
}
