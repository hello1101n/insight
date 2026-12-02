import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@gears-frontx/ui-kit";

import type { WidgetSize } from "@/api/custom-client";
import { WIDGET_SIZES } from "@/lib/custom/widget-size";

export interface WidgetMenuTarget {
  cell: string;
  title: string;
  place: number;
  anchor: HTMLElement;
  at: DOMRect;
}

export function WidgetMenu({
  target,
  open,
  size,
  onOpenChange,
  onResize,
}: {
  target: WidgetMenuTarget;
  open: boolean;
  size: WidgetSize;
  onOpenChange: (open: boolean) => void;
  onResize: (size: WidgetSize) => void;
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
      <DropdownMenuContent
        align="end"
        finalFocus={{ current: target.anchor }}
      >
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
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
