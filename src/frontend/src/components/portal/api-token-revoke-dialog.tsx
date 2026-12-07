import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Alert,
  AlertDescription,
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@gears-frontx/ui-kit";

import {
  isConflict,
  type ApiTokenEntry,
  type RevokeReason,
} from "@/api/api-tokens-client";
import { useRevokeApiToken } from "@/queries/api-tokens";

const REASONS: readonly RevokeReason[] = [
  "no_longer_needed",
  "superseded",
  "key_compromise",
];

function isRevokeReason(value: unknown): value is RevokeReason {
  return REASONS.some((reason) => reason === value);
}

function failureKey(error: unknown) {
  return isConflict(error)
    ? "api_tokens.revoke.not_active"
    : "api_tokens.revoke.failed";
}

export function ApiTokenRevokeDialog({
  entry,
  onClose,
}: {
  entry: ApiTokenEntry;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const revoke = useRevokeApiToken();
  const [reason, setReason] = useState<RevokeReason | null>(null);

  const failure = revoke.isError ? t(failureKey(revoke.error)) : null;

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !revoke.isPending) onClose();
      }}
    >
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>
            {t("api_tokens.revoke.title", { label: entry.label })}
          </DialogTitle>
          <DialogDescription>
            {t("api_tokens.revoke.description", { hint: entry.hint })}
          </DialogDescription>
        </DialogHeader>
        <div className="flex flex-col gap-1.5 text-sm">
          <label htmlFor="api-token-revoke-reason" className="font-medium">
            {t("api_tokens.revoke.reason")}
          </label>
          <Select
            value={reason}
            onValueChange={(next) =>
              setReason(isRevokeReason(next) ? next : null)
            }
          >
            <SelectTrigger id="api-token-revoke-reason" className="w-full">
              <SelectValue
                placeholder={t("api_tokens.revoke.reason_placeholder")}
              >
                {reason ? t(`api_tokens.reason.${reason}`) : null}
              </SelectValue>
            </SelectTrigger>
            <SelectContent align="start">
              {REASONS.map((option) => (
                <SelectItem key={option} value={option}>
                  {t(`api_tokens.reason.${option}`)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        {failure ? (
          <Alert variant="destructive">
            <AlertDescription>{failure}</AlertDescription>
          </Alert>
        ) : null}
        <DialogFooter>
          <Button
            variant="outline"
            onClick={onClose}
            disabled={revoke.isPending}
          >
            {t("api_tokens.revoke.cancel")}
          </Button>
          <Button
            variant="destructive"
            disabled={reason === null || revoke.isPending}
            onClick={() => {
              if (reason === null) return;
              revoke.mutate(
                { tokenId: entry.token_id, reason },
                { onSuccess: onClose }
              );
            }}
          >
            {t("api_tokens.revoke.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
