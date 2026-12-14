import { useRef } from "react";

import { Sheet, SheetContent, type SheetContentProps, SheetHeader, SheetTitle } from "@gears-frontx/ui-kit";

export interface DrawerContent {
  title: string;
  body: React.ReactNode;
}

export function IdentityDrawer({
  content,
  finalFocus,
  onClose,
}: {
  content: DrawerContent | null;
  finalFocus?: SheetContentProps["finalFocus"];
  onClose: () => void;
}) {
  const panel = useRef<HTMLDivElement>(null);

  return (
    <Sheet open={content !== null} onOpenChange={(open) => !open && onClose()}>
      {content ? (
        <SheetContent
          ref={panel}
          side="right"
          // WORKAROUND: Base UI draws no backdrop for a dialog nested in the drawer, so the drawer draws the modal scrim for it.
          className="content-start max-sm:w-full sm:max-w-xl data-nested-dialog-open:after:fixed data-nested-dialog-open:after:inset-0 data-nested-dialog-open:after:z-10 data-nested-dialog-open:after:bg-(--overlay-modal)"
          // SAFETY: the first control of a drawer can be a decision, and the Enter that opened the drawer must not reach it.
          initialFocus={panel}
          finalFocus={finalFocus}
        >
          <SheetHeader>
            <SheetTitle className="truncate pr-8">{content.title}</SheetTitle>
          </SheetHeader>
          {content.body}
        </SheetContent>
      ) : null}
    </Sheet>
  );
}
