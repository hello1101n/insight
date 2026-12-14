import { Ellipsis } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { PersonAccountEntry } from "@/api/identity-client";
import type { MoveDecision } from "@/components/portal/identities/move-confirm";
import { SeparateLabel } from "@/components/portal/identities/panel-parts";
import { rowActionProps } from "@/components/portal/identities/row-action";
import {
  Badge,
  Button,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@gears-frontx/ui-kit";
import { accountKey } from "@/lib/identities/account-key";
import { detachOffered } from "@/lib/identities/decision";
import { sourceLabel } from "@/lib/identities/review-rows";
import { singlePress } from "@/lib/identities/single-press";

export function PersonAccounts({
  personId,
  accounts,
  running,
  onDecide,
  onReassign,
}: {
  personId: string;
  accounts: readonly PersonAccountEntry[];
  running: boolean;
  onDecide: (account: PersonAccountEntry, decision: MoveDecision) => void;
  onReassign: (account: PersonAccountEntry) => void;
}) {
  const { t } = useTranslation();
  if (accounts.length === 0) {
    return <p className="text-sm text-muted-foreground">{t("identities.person.no_accounts")}</p>;
  }

  return (
    <ul className="flex flex-col gap-2">
      {accounts.map((account, index) => (
        <AccountLine
          key={accountKey(account)}
          index={index}
          account={account}
          separable={detachOffered(personId, accounts.length)}
          running={running}
          onDecide={(decision) => onDecide(account, decision)}
          onReassign={() => onReassign(account)}
        />
      ))}
    </ul>
  );
}

function AccountLine({
  index,
  account,
  separable,
  running,
  onDecide,
  onReassign,
}: {
  index: number;
  account: PersonAccountEntry;
  separable: boolean;
  running: boolean;
  onDecide: (decision: MoveDecision) => void;
  onReassign: () => void;
}) {
  const { t } = useTranslation();
  const label = sourceLabel(account);
  const names = [...new Set([account.email?.trim(), account.username?.trim()])]
    .filter(Boolean)
    .join(" · ");

  return (
    <li data-index={index} className="flex items-center gap-2 rounded-md border p-2">
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-sm font-medium select-text">{label}</span>
        {names ? (
          <span className="truncate text-xs text-muted-foreground select-text">{names}</span>
        ) : null}
      </span>
      {account.bound_by_operator ? (
        <Badge variant="outline">{t("identities.account.by_admin")}</Badge>
      ) : null}
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <Button
              type="button"
              variant="ghost"
              size="sm"
              icon={<Ellipsis />}
              disabled={running}
              aria-label={t("identities.person.account_actions", { label })}
              {...rowActionProps(accountKey(account))}
            />
          }
        />
        <DropdownMenuContent align="end" className="w-max">
          <DropdownMenuItem onClick={onReassign}>
            {t("identities.person.reassign")}
          </DropdownMenuItem>
          <DropdownMenuItem {...singlePress(() => onDecide({ kind: "not_a_person" }))}>
            {t("identities.review.not_a_person", { count: 1 })}
          </DropdownMenuItem>
          {separable ? (
            <DropdownMenuItem {...singlePress(() => onDecide({ kind: "separate" }))}>
              <SeparateLabel />
            </DropdownMenuItem>
          ) : null}
        </DropdownMenuContent>
      </DropdownMenu>
    </li>
  );
}
