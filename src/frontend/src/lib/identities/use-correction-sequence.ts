import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@gears-frontx/ui-kit";

import type { CorrectionResponse } from "@/api/identity-client";
import {
  combineOutcomes,
  fullyDecided,
  refusedCount,
} from "@/lib/identities/outcomes";
import { apiErrorReason } from "@/lib/query-console/api-error";

export function useCorrectionSequence<TArgs>(
  verb: { mutateAsync: (args: TArgs) => Promise<CorrectionResponse> },
  landedNote?: (applied: number) => string
) {
  const { t } = useTranslation();
  const [running, setRunning] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  const reportOutlivingDialog = (reason: string, applied: number) => {
    setFailure(reason);
    toast.add({
      type: "error",
      title: reason,
      description: applied > 0 ? landedNote?.(applied) : undefined,
    });
  };

  const run = async (calls: readonly TArgs[], onDecided: () => void) => {
    if (running) return;
    setRunning(true);
    setFailure(null);

    const landed: CorrectionResponse[] = [];
    for (const call of calls) {
      try {
        landed.push(await verb.mutateAsync(call));
      } catch (error) {
        setRunning(false);
        reportOutlivingDialog(
          apiErrorReason(error, t("identities.dialogs.failed")),
          combineOutcomes(landed).applied
        );
        return;
      }
    }
    setRunning(false);

    const result = combineOutcomes(landed);
    if (!fullyDecided(result)) {
      const refused = refusedCount(result);
      reportOutlivingDialog(
        refused > 0
          ? t("identities.outcomes.toast_refused", { count: refused })
          : t("identities.dialogs.failed"),
        result.applied
      );
      return;
    }

    toast.add({
      type: "success",
      title: t("identities.outcomes.toast_applied", { count: result.applied }),
    });
    onDecided();
  };

  return { running, failure, run, clearFailure: () => setFailure(null) };
}
