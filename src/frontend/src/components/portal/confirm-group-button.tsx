import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button, Textarea } from "@gears-frontx/ui-kit";

import {
  MAX_BINDINGS_PER_CALL,
  toWireAccountRef,
  type AttentionItem,
  type WireBinding,
} from "@/api/identity-client";
import { ConfirmDialog } from "@/components/confirm-dialog";
import { useCorrectionSequence } from "@/lib/identities/use-correction-sequence";
import { useBindAccounts } from "@/queries/identity-resolution";

function chunk(bindings: WireBinding[]): WireBinding[][] {
  const calls: WireBinding[][] = [];
  for (let at = 0; at < bindings.length; at += MAX_BINDINGS_PER_CALL) {
    calls.push(bindings.slice(at, at + MAX_BINDINGS_PER_CALL));
  }
  return calls;
}

export function ConfirmGroupButton({
  items,
  className,
}: {
  items: AttentionItem[];
  className?: string;
}) {
  const { t } = useTranslation();
  const sequence = useCorrectionSequence();
  const bind = useBindAccounts();
  const [open, setOpen] = useState(false);
  const [comment, setComment] = useState("");

  const bindings: WireBinding[] = items.flatMap((item) =>
    item.bound_to
      ? [
          {
            account: toWireAccountRef(item),
            person_id: item.bound_to,
          },
        ]
      : [],
  );

  const close = () => {
    setOpen(false);
    setComment("");
    sequence.clearFailure();
  };

  return (
    <>
      <Button
        type="button"
        size="sm"
        variant="outline"
        className={className}
        onClick={() => setOpen(true)}
      >
        {t("identities.actions.confirm_group", { count: bindings.length })}
      </Button>
      {open ? (
        <ConfirmDialog
          open
          onOpenChange={(next) => !next && close()}
          title={t("identities.dialogs.confirm_group_title", {
            count: bindings.length,
          })}
          description={t("identities.dialogs.confirm_group_description")}
          confirmLabel={t("identities.actions.confirm")}
          isPending={sequence.running}
          confirmDisabled={comment.trim().length === 0}
          error={sequence.failure}
          onConfirm={() =>
            void sequence
              .run(
                chunk(bindings).map(
                  (call) => () => bind.mutateAsync({ bindings: call, comment }),
                ),
                (outcome) =>
                  t("identities.outcomes.toast_applied", {
                    count: outcome.applied,
                  }),
              )
              .then((report) => {
                if (report.failure === null) close();
              })
          }
        >
          <Textarea
            value={comment}
            onChange={(event) => setComment(event.target.value)}
            placeholder={t("identities.dialogs.confirm_group_comment")}
            rows={3}
            aria-label={t("identities.dialogs.confirm_group_comment")}
          />
        </ConfirmDialog>
      ) : null}
    </>
  );
}
