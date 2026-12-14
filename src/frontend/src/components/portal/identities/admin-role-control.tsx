import { useState } from "react";
import { useTranslation } from "react-i18next";

import { DecisionConfirm } from "@/components/portal/identities/decision-confirm";
import { Badge, Button } from "@gears-frontx/ui-kit";
import { apiErrorReason } from "@/lib/query-console/api-error";
import { useIsAdmin } from "@/queries/identity-me";
import { useGrantAdmin, usePersonAdminRole, useRevokeAdmin } from "@/queries/person-roles";

const LAST_ADMIN_REASON = "last_admin_protected";

function isLastAdminRefusal(error: unknown): boolean {
  if (typeof error !== "object" || error === null) return false;
  const body = (error as { body?: unknown }).body;
  if (typeof body !== "object" || body === null) return false;
  const context = (body as { context?: unknown }).context;
  if (typeof context !== "object" || context === null) return false;
  return (context as { reason?: unknown }).reason === LAST_ADMIN_REASON;
}

export function AdminRoleControl({ personId, name }: { personId: string; name: string }) {
  const { t } = useTranslation();
  const [confirming, setConfirming] = useState(false);
  const viewer = useIsAdmin();
  const held = usePersonAdminRole(viewer.isAdmin ? personId : null);
  const grant = useGrantAdmin(personId);
  const revoke = useRevokeAdmin(personId);

  if (viewer.isError) {
    return (
      <Button
        variant="ghost"
        size="sm"
        onClick={() => viewer.retry()}
      >
        {t("identities.person.admin_viewer_unknown")}
      </Button>
    );
  }

  if (!viewer.isAdmin) return null;

  if (held.isUnknown) {
    return (
      <span className="text-muted-foreground text-xs">
        {t("identities.person.admin_unknown")}
      </span>
    );
  }

  const refusedAsLastAdmin = isLastAdminRefusal(revoke.error);
  const failed = !refusedAsLastAdmin && (grant.isError || revoke.isError);

  return (
    <>
      {held.isAdmin ? (
        <Badge variant="secondary">{t("identities.person.admin_badge")}</Badge>
      ) : null}
      {held.isPending ? null : held.isAdmin ? (
        <Button
          variant="outline"
          size="sm"
          disabled={revoke.isPending || held.personRoleId == null}
          onClick={() => setConfirming(true)}
        >
          {t("identities.person.admin_revoke")}
        </Button>
      ) : (
        <Button
          variant="outline"
          size="sm"
          disabled={grant.isPending}
          onClick={() => grant.mutate()}
        >
          {t("identities.person.admin_grant")}
        </Button>
      )}
      {refusedAsLastAdmin ? (
        <span className="text-destructive text-xs">
          {t("identities.person.admin_last")}
        </span>
      ) : failed ? (
        <span className="text-destructive text-xs">
          {apiErrorReason(
            grant.error ?? revoke.error,
            t("identities.person.admin_failed")
          )}
        </span>
      ) : null}
      {confirming ? (
        <DecisionConfirm
          onClose={() => setConfirming(false)}
          title={t("identities.person.admin_revoke_title", { name })}
          description={t("identities.person.admin_revoke_description", { name })}
          confirmLabel={t("identities.person.admin_revoke")}
          destructive
          running={revoke.isPending}
          onConfirm={() => {
            if (!held.personRoleId) return;
            revoke.mutate(held.personRoleId, { onSettled: () => setConfirming(false) });
          }}
        />
      ) : null}
    </>
  );
}
