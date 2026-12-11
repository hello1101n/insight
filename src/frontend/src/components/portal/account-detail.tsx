import { useTranslation } from "react-i18next";

import type { AttentionItem, PersonSummary } from "@/api/identity-client";
import { AccountActions } from "@/components/portal/account-actions";
import { HistoryEvents } from "@/components/portal/identities/account-history";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import type { AccountRef } from "@/lib/identities/account-key";
import { holderCard, isQueueItem } from "@/lib/identities/cases";
import { accountTrail } from "@/lib/identities/trail";
import { useAccountBinding } from "@/queries/identity-resolution";

export function AccountDetail({
  accountRef,
  queueItem,
  vouched = false,
  holder,
  onDecided,
}: {
  accountRef: AccountRef;
  queueItem: AttentionItem | undefined;
  vouched?: boolean;
  holder?: PersonSummary | null;
  onDecided?: () => void;
}) {
  const { t } = useTranslation();
  const binding = useAccountBinding(accountRef);

  if (binding.isLoading) return <CenteredSpinner className="min-h-40" />;
  if (binding.isError) {
    return (
      <ComingSoon
        variant="card"
        state="error"
        label={t("identities.detail.load_failed")}
        onRetry={() => void binding.refetch()}
      />
    );
  }
  if (!binding.data) return null;

  const neverSeen =
    !vouched &&
    queueItem == null &&
    binding.data.person_id == null &&
    binding.data.history.length === 0;
  if (neverSeen) {
    return (
      <ComingSoon
        variant="card"
        state="empty"
        label={t("identities.detail.not_found")}
      />
    );
  }

  const candidates = queueItem?.candidates ?? [];
  const boundCard = holderCard(
    binding.data.person_id ?? null,
    holder,
    candidates
  );
  const events = accountTrail(binding.data.history, binding.data.operations);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto">
      <div className="shrink-0">
        <AccountActions
          accountRef={accountRef}
          binding={binding.data}
          candidates={candidates}
          holder={boundCard}
          queued={queueItem != null && isQueueItem(queueItem.kind)}
          onDecided={onDecided}
        />
      </div>
      <section className="flex min-h-0 flex-1 flex-col">
        <SectionLabel>{t("identities.detail.history")}</SectionLabel>
        <div className="flex min-h-48 flex-1 flex-col overflow-y-auto pe-1">
          <HistoryEvents
            events={events}
            known={boundCard ? [...candidates, boundCard] : candidates}
          />
        </div>
      </section>
    </div>
  );
}

function SectionLabel({ children }: { children: React.ReactNode }) {
  return (
    <div className="mb-1.5 text-xs font-medium tracking-wide text-muted-foreground uppercase">
      {children}
    </div>
  );
}
