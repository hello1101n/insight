import { useState } from "react";
import { useTranslation } from "react-i18next";
import { KeyRound, MoreHorizontal, Plus } from "lucide-react";
import {
  Badge,
  Button,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuTrigger,
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Switch,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@gears-frontx/ui-kit";

import type { ApiTokenEntry } from "@/api/api-tokens-client";
import { ApiTokenCreateDialog } from "@/components/portal/api-token-create-dialog";
import { ApiTokenRevokeDialog } from "@/components/portal/api-token-revoke-dialog";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import { formatUtcClock } from "@/lib/format";
import { tokenStanding } from "@/lib/portal/api-token-lifetime";
import { TEXT_NAME } from "@/lib/type-scale";
import { useApiTokens } from "@/queries/api-tokens";

const DATE_PATTERN = "d MMM yyyy";

export function ApiTokensView() {
  const { t } = useTranslation();
  const [creating, setCreating] = useState(false);
  const [includeInactive, setIncludeInactive] = useState(false);

  return (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-4 p-6">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex max-w-2xl flex-col gap-1">
          <h2 className={TEXT_NAME}>{t("api_tokens.title")}</h2>
          <p className="text-sm text-muted-foreground">
            {t("api_tokens.subtitle")}
          </p>
        </div>
        <Button icon={<Plus />} onClick={() => setCreating(true)}>
          {t("api_tokens.create_token")}
        </Button>
      </div>
      <label className="flex items-center gap-2 self-end text-sm">
        <Switch
          checked={includeInactive}
          onCheckedChange={setIncludeInactive}
        />
        {t("api_tokens.list.show_inactive")}
      </label>
      <TokenList includeInactive={includeInactive} />
      {creating ? (
        <ApiTokenCreateDialog onClose={() => setCreating(false)} />
      ) : null}
    </div>
  );
}

function TokenList({ includeInactive }: { includeInactive: boolean }) {
  const { t } = useTranslation();
  const tokens = useApiTokens(includeInactive);
  const [revoking, setRevoking] = useState<ApiTokenEntry | null>(null);
  const [now] = useState(() => new Date());

  if (tokens.isPending) return <CenteredSpinner />;
  if (tokens.isError) {
    return (
      <ComingSoon
        variant="row"
        state="error"
        label={t("api_tokens.list.load_failed")}
      />
    );
  }

  const entries = tokens.data.pages.flatMap((page) => page.items);
  if (entries.length === 0) return <NoTokens />;

  return (
    <>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>{t("api_tokens.list.name")}</TableHead>
            <TableHead>{t("api_tokens.list.token")}</TableHead>
            <TableHead>{t("api_tokens.list.status")}</TableHead>
            <TableHead>{t("api_tokens.list.expires")}</TableHead>
            <TableHead>
              <span className="sr-only">{t("api_tokens.list.actions")}</span>
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {entries.map((entry) => (
            <TokenRow
              key={entry.token_id}
              entry={entry}
              now={now}
              onRevoke={() => setRevoking(entry)}
            />
          ))}
        </TableBody>
      </Table>
      {tokens.hasNextPage ? (
        <Button
          variant="outline"
          className="self-center"
          disabled={tokens.isFetchingNextPage}
          onClick={() => void tokens.fetchNextPage()}
        >
          {t("api_tokens.list.load_more")}
        </Button>
      ) : null}
      {revoking ? (
        <ApiTokenRevokeDialog
          entry={revoking}
          onClose={() => setRevoking(null)}
        />
      ) : null}
    </>
  );
}

function NoTokens() {
  const { t } = useTranslation();

  return (
    <Empty className="rounded-lg border border-dashed border-border py-10">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <KeyRound />
        </EmptyMedia>
        <EmptyTitle>{t("api_tokens.list.empty_title")}</EmptyTitle>
        <EmptyDescription>
          {t("api_tokens.list.empty_description")}
        </EmptyDescription>
      </EmptyHeader>
    </Empty>
  );
}

function TokenRow({
  entry,
  now,
  onRevoke,
}: {
  entry: ApiTokenEntry;
  now: Date;
  onRevoke: () => void;
}) {
  const { t } = useTranslation();
  const active = entry.status === "active";

  return (
    <TableRow className={active ? undefined : "text-muted-foreground"}>
      <TableCell>
        <span className="flex flex-col">
          <span className={active ? "font-medium" : undefined}>
            {entry.label}
          </span>
          <span className="text-xs text-muted-foreground">
            <TokenHistory entry={entry} />
          </span>
        </span>
      </TableCell>
      <TableCell>
        <code className="font-mono text-xs">{entry.hint}</code>
      </TableCell>
      <TableCell>
        <StatusBadge entry={entry} now={now} />
      </TableCell>
      <TableCell className="whitespace-nowrap">
        {formatUtcClock(entry.expires_at, DATE_PATTERN)}
      </TableCell>
      <TableCell className="text-right">
        {active ? (
          <DropdownMenu>
            <DropdownMenuTrigger
              render={
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<MoreHorizontal />}
                  aria-label={t("api_tokens.list.actions_named", {
                    label: entry.label,
                  })}
                />
              }
            />
            <DropdownMenuContent align="end">
              <DropdownMenuGroup>
                <DropdownMenuItem variant="destructive" onClick={onRevoke}>
                  {t("api_tokens.list.revoke")}
                </DropdownMenuItem>
              </DropdownMenuGroup>
            </DropdownMenuContent>
          </DropdownMenu>
        ) : null}
      </TableCell>
    </TableRow>
  );
}

function TokenHistory({ entry }: { entry: ApiTokenEntry }) {
  const { t } = useTranslation();

  if (entry.revoked_at !== null && entry.revoke_reason !== null) {
    return t("api_tokens.list.revoked_on", {
      reason: t(`api_tokens.reason.${entry.revoke_reason}`),
      date: formatUtcClock(entry.revoked_at, DATE_PATTERN),
    });
  }
  return t("api_tokens.list.created_on", {
    date: formatUtcClock(entry.created_at, DATE_PATTERN),
  });
}

function StatusBadge({ entry, now }: { entry: ApiTokenEntry; now: Date }) {
  const { t } = useTranslation();
  const standing = tokenStanding(entry, now);

  switch (standing.kind) {
    case "active":
      return (
        <Badge variant="success" dot>
          {t("api_tokens.status.active")}
        </Badge>
      );
    case "expiring":
      return (
        <Badge variant="warning" dot>
          {t("api_tokens.status.expiring", { count: standing.days })}
        </Badge>
      );
    case "expired":
      return (
        <Badge variant="secondary">{t("api_tokens.status.expired")}</Badge>
      );
    case "revoked":
      return <Badge variant="danger">{t("api_tokens.status.revoked")}</Badge>;
  }
}
