import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { PersonCombobox } from "@/components/portal/identities/person-combobox";

export function SomeoneElsePicker({
  label,
  exclude,
  value = null,
  onPick,
  onRevert,
}: {
  label: string;
  exclude: readonly PersonSummary[];
  value?: PersonSummary | null;
  onPick: (person: PersonSummary) => void;
  onRevert?: () => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);

  return (
    <PersonCombobox
      suggested={[]}
      value={value}
      exclude={exclude}
      label={label}
      placeholder={t("identities.table.choose_person")}
      open={open}
      onOpenChange={setOpen}
      onPick={onPick}
      onRevert={onRevert}
    />
  );
}
