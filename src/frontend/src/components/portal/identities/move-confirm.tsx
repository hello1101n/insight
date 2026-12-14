import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { ConfirmDialog } from "@/components/confirm-dialog";
import { personName } from "@/lib/identities/person-display";

export function MoveConfirm({
  label,
  from,
  to,
  running,
  onConfirm,
  onClose,
}: {
  label: string;
  from: PersonSummary;
  to: PersonSummary;
  running: boolean;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const nameOf = (person: PersonSummary) => personName(person) ?? t("identities.person.unnamed");

  return (
    <ConfirmDialog
      open
      onOpenChange={(open) => !open && onClose()}
      title={t("identities.person.move_title", { label, name: nameOf(to) })}
      description={t("identities.person.move_description", { name: nameOf(from) })}
      confirmLabel={t("identities.person.move_confirm")}
      isPending={running}
      onConfirm={onConfirm}
    />
  );
}
