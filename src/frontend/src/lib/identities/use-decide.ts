import { useTranslation } from "react-i18next";

import type { CorrectionResponse, PersonSummary } from "@/api/identity-client";
import {
  correctionCalls,
  type CorrectionCall,
  type DecidedAccount,
  type Decision,
} from "@/lib/identities/decision";
import { personName } from "@/lib/identities/person-display";
import {
  useCorrectionSequence,
  type SequenceReport,
} from "@/lib/identities/use-correction-sequence";
import {
  useBindAccounts,
  useDetachAccount,
  useExcludeAccount,
} from "@/queries/identity-resolution";

export type DecideAccounts = (
  accounts: readonly DecidedAccount[],
  decision: Decision,
) => Promise<SequenceReport | null>;

function peopleOf(decision: Decision): PersonSummary[] {
  switch (decision.kind) {
    case "assign":
      return [decision.person];
    case "assign_each":
      return [...decision.people.values()];
    case "keep":
    case "not_a_person":
    case "separate":
      return [];
  }
}

export function useDecide() {
  const { t } = useTranslation();
  const sequence = useCorrectionSequence();
  const bind = useBindAccounts();
  const exclude = useExcludeAccount();
  const detach = useDetachAccount();

  const send = (call: CorrectionCall, people: readonly PersonSummary[]): Promise<CorrectionResponse> => {
    switch (call.verb) {
      case "bind":
        return bind.mutateAsync({ bindings: call.bindings, people });
      case "exclude":
        return exclude.mutateAsync({ account: call.account });
      case "detach":
        return detach.mutateAsync({ account: call.account });
    }
  };

  const doneTitle = (decision: Decision, count: number): string => {
    switch (decision.kind) {
      case "assign":
        return t("identities.decisions.assigned", {
          count,
          name: personName(decision.person) ?? t("identities.person.unnamed"),
        });
      case "assign_each":
        return t("identities.decisions.assigned_each", { count });
      case "keep":
        return t("identities.decisions.kept", { count });
      case "not_a_person":
        return t("identities.decisions.not_a_person", { count });
      case "separate":
        return t("identities.decisions.separated", { count });
    }
  };

  const decide: DecideAccounts = (accounts, decision) => {
    const people = peopleOf(decision);
    return sequence.run(
      correctionCalls(accounts, decision).map((call) => () => send(call, people)),
      (outcome) => doneTitle(decision, outcome.applied),
    );
  };

  return { decide, running: sequence.running };
}
