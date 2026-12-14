import { TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { PersonCombobox } from "@/components/portal/identities/person-combobox";
import { OutcomeAlert } from "@/components/portal/outcome-alert";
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
import { samePerson } from "@/lib/identities/match-rows";
import { singlePress } from "@/lib/identities/single-press";
import { TEXT_EYEBROW } from "@/lib/type-scale";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";
import { useSeparateOffered } from "@/lib/identities/use-separate-offered";

export function SectionLabel({ children }: { children: React.ReactNode }) {
  return (
    <div className={TEXT_EYEBROW}>{children}</div>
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

export function PersonPickDialog({
  title,
  excludeIds = [],
  suggested = [],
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
  const exclude = excludeIds.map((person_id) => ({ person_id }));
  const offered = suggested.filter((person) => !exclude.some((each) => samePerson(each, person)));

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="flex max-h-[min(29rem,85vh)] flex-col content-start sm:max-w-lg">
        {/* WORKAROUND: the kit header leaves no room for the close button, so a long title wraps before it. */}
        <DialogHeader className="pe-14">
          <DialogTitle>{title}</DialogTitle>
        </DialogHeader>
        <PersonCombobox
          inline
          suggested={offered.map((person) => ({ person, hasEmail: false, holds: false }))}
          exclude={exclude}
          hint={emptyHint}
          onPick={onPick}
        />
      </DialogContent>
    </Dialog>
  );
}
