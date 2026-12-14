import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { PersonCombobox } from "@/components/portal/identities/person-combobox";

export function SomeoneElsePicker({
  exclude,
  onPick,
}: {
  exclude: readonly PersonSummary[];
  onPick: (person: PersonSummary) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);

  return (
    <PersonCombobox
      suggested={[]}
      value={null}
      exclude={exclude}
      label={t("identities.review.someone_else")}
      placeholder={t("identities.table.choose_person")}
      open={open}
      onOpenChange={setOpen}
      onPick={onPick}
    />
  );
}
