import { ChevronDown } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { AttentionItem, PersonSummary } from "@/api/identity-client";
import { AccountHistory } from "@/components/portal/identities/account-history";
import {
  Badge,
  Button,
  Checkbox,
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@gears-frontx/ui-kit";
import { accountKey } from "@/lib/identities/account-key";
import { accountLabel, isInactive } from "@/lib/identities/review-rows";

export function ReviewAccounts({
  accounts,
  byEmail,
  people,
  unchecked,
  onToggle,
}: {
  accounts: readonly AttentionItem[];
  byEmail: boolean;
  people: readonly PersonSummary[];
  unchecked: ReadonlySet<string>;
  onToggle: (key: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <section className="flex flex-col gap-2">
      <SectionLabel>
        {byEmail ? t("identities.review.accounts_email") : t("identities.review.accounts_one")}
      </SectionLabel>
      <ul className="flex flex-col gap-2">
        {accounts.map((account) => {
          const key = accountKey(account);
          return (
            <AccountLine
              key={key}
              account={account}
              people={people}
              checked={!unchecked.has(key)}
              onToggle={() => onToggle(key)}
            />
          );
        })}
      </ul>
    </section>
  );
}

function AccountLine({
  account,
  people,
  checked,
  onToggle,
}: {
  account: AttentionItem;
  people: readonly PersonSummary[];
  checked: boolean;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const label = accountLabel(account);
  const facts = [
    account.display_name?.trim() === label ? null : account.display_name,
    account.job_title,
    account.department,
    account.manager_email
      ? t("identities.review.reports_to", { manager: account.manager_email })
      : null,
  ]
    .map((fact) => fact?.trim())
    .filter(Boolean)
    .join(" · ");

  return (
    <li className="rounded-md border">
      <Collapsible>
        <div className="flex items-start gap-2 p-2">
          <div className="flex min-w-0 flex-1 items-start gap-2">
            <Checkbox
              checked={checked}
              onCheckedChange={onToggle}
              aria-label={t("identities.review.include", { label })}
            />
            <span className="flex min-w-0 flex-col">
              <span className="truncate text-sm font-medium select-text">{label}</span>
              <span className="truncate font-mono text-xs text-muted-foreground select-text">
                {account.source} · {account.account_id}
              </span>
              {facts ? (
                <span className="truncate text-xs text-muted-foreground">{facts}</span>
              ) : null}
            </span>
          </div>
          {isInactive(account) ? (
            <Badge variant="secondary">{t("identities.review.inactive")}</Badge>
          ) : null}
          <CollapsibleTrigger
            render={
              <Button
                type="button"
                variant="ghost"
                size="sm"
                end={<ChevronDown aria-hidden />}
              />
            }
          >
            {t("identities.review.history")}
          </CollapsibleTrigger>
        </div>
        <CollapsibleContent>
          <div className="px-2 pb-2">
            <AccountHistory accountRef={account} known={people} />
          </div>
        </CollapsibleContent>
      </Collapsible>
    </li>
  );
}

export function SectionLabel({ children }: { children: React.ReactNode }) {
  return (
    <div className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
      {children}
    </div>
  );
}
