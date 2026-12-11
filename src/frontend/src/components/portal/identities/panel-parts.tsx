import { Ellipsis, TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { OutcomeAlert } from "@/components/portal/outcome-alert";
import { PersonPicker } from "@/components/portal/person-picker";
import {
  Alert,
  AlertDescription,
  Button,
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@gears-frontx/ui-kit";
import { type DecidedAccount, detachOffered } from "@/lib/identities/decision";
import { singlePress } from "@/lib/identities/single-press";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";
import { usePersonAccounts } from "@/queries/identity-resolution";

export function SectionLabel({ children }: { children: React.ReactNode }) {
  return (
    <div className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
      {children}
    </div>
  );
}

export function DecisionReport({ report }: { report: SequenceReport | null }) {
  if (report?.failure == null) return null;
  if (report.outcome.items.length > 0) return <OutcomeAlert outcome={report.outcome} />;
  return (
    <Alert variant="destructive">
      <TriangleAlert />
      <AlertDescription>{report.failure}</AlertDescription>
    </Alert>
  );
}

export function SeparateMenu({
  account,
  disabled,
  onSeparate,
}: {
  account: DecidedAccount | undefined;
  disabled: boolean;
  onSeparate: () => void;
}) {
  const { t } = useTranslation();
  const holder = account?.bound_to ?? null;
  const owned = usePersonAccounts(account ? holder : null);
  if (!account || !detachOffered(holder, owned.data?.accounts.length)) return null;

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button type="button" variant="ghost" size="sm" icon={<Ellipsis />}>
            {t("identities.review.more")}
          </Button>
        }
      />
      <DropdownMenuContent align="end">
        <DropdownMenuItem disabled={disabled} {...singlePress(onSeparate)}>
          <SeparateLabel />
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export function SeparateLabel() {
  const { t } = useTranslation();
  return (
    <span className="flex flex-col">
      <span>{t("identities.review.separate")}</span>
      <span className="text-xs text-muted-foreground">
        {t("identities.review.separate_description")}
      </span>
    </span>
  );
}

export function PersonPickDialog({
  title,
  excludeIds,
  onPick,
  onClose,
}: {
  title: string;
  excludeIds?: string[];
  onPick: (person: PersonSummary) => void;
  onClose: () => void;
}) {
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
        </DialogHeader>
        <PersonPicker excludeIds={excludeIds} onPick={onPick} />
      </DialogContent>
    </Dialog>
  );
}
