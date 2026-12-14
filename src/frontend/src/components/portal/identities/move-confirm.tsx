import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { ConfirmDialog } from "@/components/confirm-dialog";
import type { Decision } from "@/lib/identities/decision";
import { personName, personNames } from "@/lib/identities/person-display";

export type MoveDecision = Extract<Decision, { kind: "assign" | "not_a_person" | "separate" }>;

function wording(decision: MoveDecision, label: string, t: TFunction) {
  switch (decision.kind) {
    case "assign": {
      const name = personName(decision.person) ?? t("identities.person.unnamed");
      return {
        title: t("identities.person.move_title", { label, name }),
        confirmLabel: t("identities.person.move_confirm"),
        destructive: false,
      };
    }
    case "not_a_person":
      return {
        title: t("identities.person.not_a_person_title", { label }),
        confirmLabel: t("identities.person.not_a_person_confirm"),
        destructive: true,
      };
    case "separate":
      return {
        title: t("identities.person.separate_title", { label }),
        confirmLabel: t("identities.person.separate_confirm"),
        destructive: false,
      };
  }
}

export function MoveConfirm({
  label,
  decision,
  from,
  count,
  running,
  onConfirm,
  onClose,
}: {
  label: string;
  decision: MoveDecision;
  from: readonly PersonSummary[];
  count: number;
  running: boolean;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const holders = personNames(from, t("identities.person.unnamed"), i18n.language);

  return (
    <ConfirmDialog
      open
      onOpenChange={(open) => !open && onClose()}
      {...wording(decision, label, t)}
      description={t("identities.person.move_description", { count, name: holders })}
      isPending={running}
      onConfirm={onConfirm}
    />
  );
}
