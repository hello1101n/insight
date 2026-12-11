import { useNavigate } from "@tanstack/react-router";
import { Search } from "lucide-react";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { AccountScope } from "@/components/portal/identities/account-scope";
import { ReviewScope } from "@/components/portal/identities/review-scope";
import { PersonAccountsView } from "@/components/portal/person-accounts-view";
import { SourceFilter } from "@/components/portal/source-filter";
import { Badge, Input, Tabs, TabsList, TabsTrigger } from "@gears-frontx/ui-kit";
import { formatSources, normalizeSources, parseSources } from "@/lib/identities/sources";
import { useReviewQueue } from "@/lib/identities/use-review-queue";
import { DEFAULT_SCOPE, parseScope, SCOPES } from "@/lib/portal/identity-scopes";
import {
  type IdentitiesSearch,
  usePortalSearch,
  useSetPortalSearch,
} from "@/lib/portal/portal-search";
import { MAX_SEARCH_CHARS, useAccountSources } from "@/queries/identity-resolution";

export function Workbench({ scope }: { scope?: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const active = parseScope(scope) ?? DEFAULT_SCOPE;
  const { src, find } = usePortalSearch();
  const setSearch = useSetPortalSearch();
  const [query, setQuery] = useState(find ?? "");
  const [queryScope, setQueryScope] = useState(active);
  if (queryScope !== active) {
    setQueryScope(active);
    setQuery(find ?? "");
  }
  const sources = useMemo(() => parseSources(src), [src]);
  const queue = useReviewQueue(sources);
  const observedSources = useAccountSources();

  const openScope = (next: string) => {
    const search = (prev: IdentitiesSearch) => ({ find: prev.find, src: prev.src });
    void navigate(
      next === DEFAULT_SCOPE
        ? { to: "/manage/identities", search }
        : { to: "/manage/identities/$mode", params: { mode: next }, search },
    );
  };

  return (
    <div
      data-testid="page-manage-identities"
      className="mx-auto flex min-h-0 w-full max-w-7xl flex-1 flex-col gap-4 p-6"
    >
      <header className="shrink-0">
        <h1 className="text-lg font-semibold tracking-tight">{t("identities.title")}</h1>
        <p className="text-sm text-muted-foreground">{t("identities.subtitle")}</p>
      </header>

      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <Tabs value={active} onValueChange={(next) => openScope(String(next))}>
          <TabsList>
            {SCOPES.map((each) => (
              <TabsTrigger key={each} value={each}>
                {t(`identities.scopes.${each}`)}{" "}
                {each === "review" && queue.count ? (
                  <Badge variant="secondary">{queue.count}</Badge>
                ) : null}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        {active === "review" || active === "accounts" ? (
          <>
            <div className="min-w-48 flex-1">
              <Input
                type="search"
                icon={<Search />}
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                  setSearch({ find: event.target.value || undefined }, { replace: true });
                }}
                placeholder={t("identities.search")}
                aria-label={t("identities.search")}
                maxLength={MAX_SEARCH_CHARS}
              />
            </div>
            <SourceFilter
              sources={normalizeSources([...(observedSources.data ?? []), ...sources])}
              picked={sources}
              failed={observedSources.isError}
              onChange={(next) => setSearch({ src: formatSources(next) })}
            />
          </>
        ) : null}
      </div>

      {active === "review" ? <ReviewScope queue={queue} query={query} /> : null}
      {active === "accounts" ? <AccountScope query={query} sources={sources} /> : null}
      {active === "people" ? <PersonAccountsView /> : null}
    </div>
  );
}
