import { Ellipsis } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { MergeDialog } from "@/components/portal/identities/merge-dialog";
import type { MoveDecision } from "@/components/portal/identities/move-confirm";
import { SeparateLabel } from "@/components/portal/identities/panel-parts";
import {
  Button,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@gears-frontx/ui-kit";
import type { DecidedAccount } from "@/lib/identities/decision";
import type { MatchRow } from "@/lib/identities/match-rows";
import { singlePress } from "@/lib/identities/single-press";
import { useSeparateOffered } from "@/lib/identities/use-separate-offered";

function SeparateItem({
  account,
  disabled,
  onSeparate,
}: {
  account: DecidedAccount | undefined;
  disabled: boolean;
  onSeparate: () => void;
}) {
  const offered = useSeparateOffered(account);
  if (!offered) return null;

  return (
    <DropdownMenuItem disabled={disabled} {...singlePress(onSeparate)}>
      <SeparateLabel />
    </DropdownMenuItem>
  );
}

export function RowMenu({
  row,
  running,
  onDecide,
  onOpen,
}: {
  row: MatchRow;
  running: boolean;
  onDecide: (decision: MoveDecision) => void;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  const [merging, setMerging] = useState(false);
  const { label, offers } = row;

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <Button
              type="button"
              variant="ghost"
              size="sm"
              icon={<Ellipsis />}
              aria-label={t("identities.table.more", { label })}
            />
          }
        />
        <DropdownMenuContent align="end">
          {offers.notAPerson ? (
            <DropdownMenuItem
              disabled={running}
              {...singlePress(() => onDecide({ kind: "not_a_person" }))}
            >
              {t("identities.table.not_a_person")}
            </DropdownMenuItem>
          ) : null}
          {offers.merge.length > 0 ? (
            <DropdownMenuItem disabled={running} onClick={() => setMerging(true)}>
              {t("identities.review.merge")}
            </DropdownMenuItem>
          ) : null}
          <SeparateItem
            account={offers.separate}
            disabled={running}
            onSeparate={() => onDecide({ kind: "separate" })}
          />
          <DropdownMenuItem onClick={onOpen}>{t("identities.table.open_details")}</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>

      {merging ? (
        <MergeDialog people={offers.merge} onClose={() => setMerging(false)} />
      ) : null}
    </>
  );
}
