import { Card, Dialog, DialogContent, DialogHeader, DialogTitle } from "@gears-frontx/ui-kit";
import { useShellLayout } from "@/lib/portal/use-shell-layout";

export interface Detail {
  title: string;
  open: boolean;
  body: (showTitle: boolean) => React.ReactNode;
}

export function SplitView({
  panelRef,
  list,
  detail,
  placeholder,
  onEscape,
  onClose,
}: {
  panelRef?: React.Ref<HTMLDivElement>;
  list: React.ReactNode;
  detail: Detail | null;
  placeholder: string | null;
  onEscape: () => void;
  onClose: () => void;
}) {
  const wide = useShellLayout() === "wide";

  return (
    <>
      <div className="grid min-h-0 flex-1 gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
        <Card variant="panel" className="flex min-h-0 flex-col gap-2 p-2">
          {list}
        </Card>

        {wide ? (
          <Card
            ref={panelRef}
            variant="panel"
            className="min-h-0 overflow-y-auto p-4"
            onKeyDown={(event: React.KeyboardEvent) => {
              if (event.key !== "Escape" || !detail) return;
              event.preventDefault();
              onEscape();
            }}
          >
            {detail ? (
              detail.body(true)
            ) : placeholder ? (
              <p className="text-sm text-muted-foreground">{placeholder}</p>
            ) : null}
          </Card>
        ) : null}
      </div>

      {!wide && detail?.open ? (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
          <DialogContent className="flex max-h-[85vh] flex-col overflow-y-auto sm:max-w-lg">
            <DialogHeader>
              <DialogTitle className="truncate">{detail.title}</DialogTitle>
            </DialogHeader>
            {detail.body(false)}
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
}
