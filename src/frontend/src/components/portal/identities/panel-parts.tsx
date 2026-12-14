import { TriangleAlert } from "lucide-react";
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
} from "@gears-frontx/ui-kit";
import type { DecidedAccount } from "@/lib/identities/decision";
import { singlePress } from "@/lib/identities/single-press";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";
import { useSeparateOffered } from "@/lib/identities/use-separate-offered";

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

export function SeparateButton({
  account,
  disabled,
  onSeparate,
}: {
  account: DecidedAccount | undefined;
  disabled: boolean;
  onSeparate: () => void;
}) {
  const { t } = useTranslation();
  const offered = useSeparateOffered(account);
  if (!offered) return null;

  return (
    <Button type="button" variant="outline" size="sm" disabled={disabled} {...singlePress(onSeparate)}>
      {t("identities.review.separate")}
    </Button>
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
  suggested,
  emptyHint,
  onPick,
  onClose,
}: {
  title: string;
  excludeIds?: string[];
  suggested?: readonly PersonSummary[];
  emptyHint?: string;
  onPick: (person: PersonSummary) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      {/* INVARIANT: the dialog is as tall as a full result list, so results never resize or move it. */}
      <DialogContent className="flex h-[29rem] max-h-[85vh] flex-col content-start sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
        </DialogHeader>
        <PersonPicker
          excludeIds={excludeIds}
          suggested={suggested}
          emptyHint={emptyHint ?? t("identities.picker.hint")}
          onPick={onPick}
          fill
        />
      </DialogContent>
    </Dialog>
  );
}
