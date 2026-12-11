import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { ConfirmDialog } from "@/components/confirm-dialog";
import { PersonLine } from "@/components/portal/identities/person-suggestion";
import { PersonPicker } from "@/components/portal/person-picker";
import {
  Button,
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@gears-frontx/ui-kit";
import type { Decision } from "@/lib/identities/decision";
import { personName } from "@/lib/identities/person-display";
import type { ReviewRow } from "@/lib/identities/review-rows";
import type { DecideAccounts } from "@/lib/identities/use-decide";

type Step =
  | { kind: "closed" }
  | { kind: "pick" }
  | { kind: "assign"; person: PersonSummary }
  | { kind: "keep" }
  | { kind: "not_a_person" };

export function SelectionBar({
  rows,
  running,
  onDecide,
  onClear,
}: {
  rows: readonly ReviewRow[];
  running: boolean;
  onDecide: DecideAccounts;
  onClear: () => void;
}) {
  const { t } = useTranslation();
  const [step, setStep] = useState<Step>({ kind: "closed" });
  const [failure, setFailure] = useState<string | null>(null);

  const accounts = rows.flatMap((row) => row.accounts);
  const count = accounts.length;
  const keepable = accounts.every((account) => Boolean(account.bound_to));

  const close = () => {
    setStep({ kind: "closed" });
    setFailure(null);
  };
  const decide = async (decision: Decision) => {
    const report = await onDecide(accounts, decision);
    if (report.failure === null) close();
    else setFailure(report.failure);
  };
  const confirm = (props: {
    title: string;
    description: string;
    confirmLabel: string;
    destructive?: boolean;
    decision: Decision;
    children?: React.ReactNode;
  }) => (
    <ConfirmDialog
      open
      onOpenChange={(open) => !open && close()}
      title={props.title}
      description={props.description}
      confirmLabel={props.confirmLabel}
      destructive={props.destructive}
      isPending={running}
      error={failure}
      onConfirm={() => void decide(props.decision)}
    >
      {props.children}
    </ConfirmDialog>
  );

  return (
    <div
      role="region"
      aria-label={t("identities.selection.count", { count: rows.length })}
      className="flex shrink-0 flex-wrap items-center gap-2 border-t pt-3"
    >
      <span className="text-sm font-medium">
        {t("identities.selection.count", { count: rows.length })}
      </span>
      <Button
        type="button"
        size="sm"
        variant="secondary"
        disabled={running}
        onClick={() => setStep({ kind: "pick" })}
      >
        {t("identities.selection.assign")}
      </Button>
      {keepable ? (
        <Button
          type="button"
          size="sm"
          variant="secondary"
          disabled={running}
          onClick={() => setStep({ kind: "keep" })}
        >
          {t("identities.selection.keep")}
        </Button>
      ) : null}
      <Button
        type="button"
        size="sm"
        variant="secondary"
        disabled={running}
        onClick={() => setStep({ kind: "not_a_person" })}
      >
        {t("identities.selection.not_a_person")}
      </Button>
      <Button type="button" size="sm" variant="ghost" disabled={running} onClick={onClear}>
        {t("identities.selection.clear")}
      </Button>

      {step.kind === "pick" ? (
        <Dialog open onOpenChange={(open) => !open && close()}>
          <DialogContent className="flex max-h-[85vh] flex-col sm:max-w-lg">
            <DialogHeader>
              <DialogTitle>{t("identities.selection.pick_title", { count })}</DialogTitle>
            </DialogHeader>
            <PersonPicker onPick={(person) => setStep({ kind: "assign", person })} />
          </DialogContent>
        </Dialog>
      ) : null}

      {step.kind === "assign"
        ? confirm({
            title: t("identities.selection.assign_title", {
              count,
              name: personName(step.person) ?? t("identities.person.unnamed"),
            }),
            description: t("identities.selection.assign_description"),
            confirmLabel: t("identities.selection.assign_confirm"),
            decision: { kind: "assign", person: step.person },
            children: <PersonLine person={step.person} />,
          })
        : null}

      {step.kind === "keep"
        ? confirm({
            title: t("identities.selection.keep_title", { count }),
            description: t("identities.selection.keep_description"),
            confirmLabel: t("identities.selection.keep_confirm"),
            decision: { kind: "keep" },
          })
        : null}

      {step.kind === "not_a_person"
        ? confirm({
            title: t("identities.selection.not_a_person_title", { count }),
            description: t("identities.selection.not_a_person_description"),
            confirmLabel: t("identities.selection.not_a_person_confirm"),
            destructive: true,
            decision: { kind: "not_a_person" },
          })
        : null}
    </div>
  );
}
