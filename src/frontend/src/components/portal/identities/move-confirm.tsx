import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { ConfirmDialog } from "@/components/confirm-dialog";
import { personName, personNames } from "@/lib/identities/person-display";

export function MoveConfirm({
  label,
  from,
  to,
  count,
  running,
  onConfirm,
  onClose,
}: {
  label: string;
  from: readonly PersonSummary[];
  to: PersonSummary;
  count: number;
  running: boolean;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const nameOf = (person: PersonSummary) => personName(person) ?? t("identities.person.unnamed");
  const holders = personNames(from, t("identities.person.unnamed"), i18n.language);

  return (
    <ConfirmDialog
      open
      onOpenChange={(open) => !open && onClose()}
      title={t("identities.person.move_title", { label, name: nameOf(to) })}
      description={t("identities.person.move_description", { count, name: holders })}
      confirmLabel={t("identities.person.move_confirm")}
      isPending={running}
      onConfirm={onConfirm}
    />
  );
}
