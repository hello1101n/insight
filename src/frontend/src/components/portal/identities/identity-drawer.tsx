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
  return (
    <Sheet open={content !== null} onOpenChange={(open) => !open && onClose()}>
      {content ? (
        <SheetContent
          side="right"
          className="content-start max-sm:w-full sm:max-w-xl"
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
