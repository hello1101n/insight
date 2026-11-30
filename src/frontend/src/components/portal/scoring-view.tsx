import { useMemo, useState } from "react";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { ChevronRight, Info } from "lucide-react";
import {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "@gears-frontx/ui-kit";

import { CustomApiError, isDenied } from "@/api/custom-client";
import type {
  ScoreDetail,
  ScoreFactor,
  ScoreList,
  ScoreRow,
} from "@/api/scoring-client";
import { useScoreDetail, useScoreList } from "@/queries/scoring";
import { formatRange } from "@/lib/date-range-label";
import { TEXT_BODY, TEXT_EYEBROW, TEXT_NAME } from "@/lib/type-scale";
import { cn } from "@/lib/utils";

const BAND_RAMP = [
  "bg-red-600",
  "bg-amber-500",
  "bg-emerald-500",
  "bg-emerald-700",
];

type SortKey = "name" | "score" | "rank" | "delta" | `pillar:${string}`;

export function ScoringScreen({ person }: { person: string }) {
  const search = useSearch({ strict: false }) as { focus?: string };
  const navigate = useNavigate();
  const list = useScoreList();
  const focus = search.focus;
  const detail = useScoreDetail(focus);

  if (list.isPending) return <Status labelKey="scoring.loading" />;
  if (list.isError) return <Status labelKey="scoring.load_failed" />;
  if (!list.data) return <Status labelKey="scoring.empty" />;

  if (focus) {
    return (
      <ScoreDetailView
        detail={detail.data}
        pending={detail.isPending}
        error={detail.error}
        onBack={() => {
          void navigate({
            to: "/people/$person/team/$view",
            params: { person, view: "score" },
            search: (prev) => ({ ...prev, focus: undefined }),
          });
        }}
      />
    );
  }
  return (
    <ScoreListView
      list={list.data}
      onOpen={(id) => {
        void navigate({
          to: "/people/$person/team/$view",
          params: { person, view: "score" },
          search: (prev) => ({ ...prev, focus: id }),
        });
      }}
    />
  );
}

export function ScoreListView({
  list,
  onOpen,
}: {
  list: ScoreList;
  onOpen: (id: string) => void;
}) {
  const { t } = useTranslation();
  const [sort, setSort] = useState<{ key: SortKey; dir: 1 | -1 }>({
    key: "rank",
    dir: 1,
  });
  const rows = useMemo(() => sortRows(list.people, sort), [list.people, sort]);

  function toggle(key: SortKey) {
    setSort((current) =>
      current.key === key
        ? { key, dir: current.dir === 1 ? -1 : 1 }
        : { key, dir: key === "name" || key === "rank" ? 1 : -1 }
    );
  }

  function open(id: string) {
    onOpen(id);
  }

  return (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-4 p-6">
      <header className="flex items-baseline justify-between gap-4">
        <h1 className="text-xl font-semibold">
          {t("nav.items.scoring")}{" "}
          <span className="font-normal text-muted-foreground">
            {list.scoring_version}
          </span>
        </h1>
        <p className="text-sm text-muted-foreground">
          {periodLabel(list.from, list.to)}
        </p>
      </header>
      <div className="overflow-x-auto rounded-xl border">
        <table className="w-full text-sm">
          <thead className="bg-muted/40 text-left">
            <tr>
              <SortHead
                label={t("scoring.person")}
                onClick={() => toggle("name")}
              />
              <SortHead
                label={t("scoring.score")}
                onClick={() => toggle("score")}
              />
              <th className="px-3 py-2 font-medium">{t("scoring.band")}</th>
              {list.show_ranks ? (
                <SortHead
                  label={t("scoring.rank_column")}
                  onClick={() => toggle("rank")}
                />
              ) : null}
              <SortHead
                label={t("scoring.delta")}
                onClick={() => toggle("delta")}
              />
              {list.pillars.map((pillar) => (
                <SortHead
                  key={pillar.id}
                  label={pillar.label}
                  onClick={() => toggle(`pillar:${pillar.id}`)}
                />
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.person_id} className="border-t hover:bg-muted/30">
                <td className="px-3 py-2">
                  <button
                    type="button"
                    className="hover:underline"
                    onClick={() => open(row.person_id)}
                  >
                    {row.name}
                  </button>
                </td>
                <td className="px-3 py-2 tabular-nums">
                  {row.scored ? row.score : "—"}
                </td>
                <td className="px-3 py-2">
                  {row.band_label ?? t("scoring.not_scored")}
                </td>
                {list.show_ranks ? (
                  <td className="px-3 py-2 tabular-nums">{row.rank ?? "—"}</td>
                ) : null}
                <td className={cn("px-3 py-2 tabular-nums", tone(row.delta))}>
                  {signed(row.delta)}
                </td>
                {list.pillars.map((pillar) => (
                  <td key={pillar.id} className="px-3 py-2 tabular-nums">
                    {row.pillars.find((item) => item.id === pillar.id)
                      ?.points ?? "—"}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export function ScoreDetailView({
  detail,
  pending,
  error,
  onBack,
}: {
  detail: ScoreDetail | undefined;
  pending: boolean;
  error: unknown;
  onBack: () => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState<string | null>(null);

  function back() {
    onBack();
  }

  if (pending) return <Status labelKey="scoring.loading" />;
  if (isDenied(error)) return <Status labelKey="scoring.cannot_see" />;
  if (error instanceof CustomApiError && error.status === 404) {
    return <Status labelKey="scoring.not_found" />;
  }
  if (error || !detail) return <Status labelKey="scoring.load_failed" />;

  const subject = detail.person;
  const points = subject.pillars.map((pillar) => pillar.points);
  const sum = points.join(" + ");

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-4 p-6">
      <button
        type="button"
        className="self-start text-sm text-muted-foreground"
        onClick={back}
      >
        ← {t("scoring.all_scores")}
      </button>
      <section className="rounded-xl border p-5">
        <div className="flex items-start justify-between gap-4">
          <div>
            <p className="text-sm text-muted-foreground">
              {t("scoring.coaching")}
            </p>
            <p className="mt-3 text-5xl font-semibold tabular-nums">
              {subject.score ?? "—"}{" "}
              <span className="text-lg font-normal text-muted-foreground">
                {t("scoring.of_100")}
              </span>
            </p>
            <p className="mt-1 text-sm">{subject.name}</p>
          </div>
          <div className="text-right text-sm">
            <p className="text-muted-foreground">
              {t("scoring.formula.version", {
                version: detail.scoring_version,
              })}
            </p>
            <p className="text-muted-foreground">{t("scoring.org_relative")}</p>
            {subject.band_label ? (
              <p className="mt-2 font-medium">{subject.band_label}</p>
            ) : (
              <p className="mt-2">{t("scoring.not_scored")}</p>
            )}
          </div>
        </div>
        <BandBar score={subject.score} bands={detail.bands} />
        {detail.show_ranks && subject.rank != null ? (
          <div className="mt-2 flex justify-between text-sm text-muted-foreground">
            <span>
              {t("scoring.rank", { rank: subject.rank, scored: detail.scored })}
            </span>
            <span>
              {t("scoring.median", {
                scored: detail.scored,
                median: detail.median ?? "—",
              })}
            </span>
          </div>
        ) : null}
      </section>

      {subject.scored && subject.change ? (
        <ChangeBlock detail={detail} />
      ) : subject.scored ? null : (
        <p className="text-sm text-muted-foreground">
          {t("scoring.not_scored_why")}
        </p>
      )}

      {subject.scored ? (
        <section className="rounded-xl border p-5">
          <h2 className="font-medium">{t("scoring.ingredients")}</h2>
          <p className="text-sm text-muted-foreground">
            {t("scoring.ingredients_help")}
          </p>
          <ul className="mt-3 divide-y">
            {subject.pillars.map((pillar) => (
              <li key={pillar.id}>
                <button
                  type="button"
                  className="flex w-full items-center gap-3 py-3 text-left"
                  onClick={() =>
                    setOpen((current) =>
                      current === pillar.id ? null : pillar.id
                    )
                  }
                >
                  <span
                    className={cn(
                      "h-2.5 w-2.5 rounded-full",
                      bandClass(detail.bands, pillar.band_id)
                    )}
                  />
                  <span className="flex-1">
                    <span className="block text-xs text-muted-foreground">
                      {pillar.weight}% ·{" "}
                      {t("scoring.factor_count", {
                        count: pillar.factors.length,
                      })}
                    </span>
                    <span className="font-medium">{pillar.label}</span>
                  </span>
                  <span className="text-sm text-muted-foreground">
                    {pillar.band_label}
                  </span>
                  <span className="w-16 text-right tabular-nums">
                    {pillar.points} pts
                  </span>
                </button>
                {open === pillar.id ? (
                  <ul className="mb-3 ml-6 text-sm text-muted-foreground">
                    {pillar.factors.map((factor) => (
                      <li key={factor.id} className="py-1">
                        {factor.label}: {formatRaw(factor.raw)}{" "}
                        {factor.unit ?? ""} · {t("scoring.team_median")}{" "}
                        {factor.median == null ? "—" : formatRaw(factor.median)}
                      </li>
                    ))}
                  </ul>
                ) : null}
              </li>
            ))}
          </ul>
          <p className="text-sm tabular-nums">
            {sum} = {subject.score}
          </p>
        </section>
      ) : null}

      {detail.show_ranks && subject.ahead ? (
        <p className="text-sm">
          {subject.ahead.rank == null || subject.ahead.gap == null
            ? t("scoring.behind_hidden", {
                name: subject.ahead.name,
                pillar: subject.ahead.pillar_label,
              })
            : t("scoring.behind", {
                rank: subject.ahead.rank,
                name: subject.ahead.name,
                gap: subject.ahead.gap,
                pillar: subject.ahead.pillar_label,
              })}
          {subject.ahead.you != null && subject.ahead.them != null
            ? ` — ${t("scoring.versus", {
                you: formatRaw(subject.ahead.you),
                them: formatRaw(subject.ahead.them),
                unit: subject.ahead.unit ?? subject.ahead.factor_label ?? "",
              })}`
            : null}
        </p>
      ) : null}

      {subject.context.map((item) => (
        <p key={item.id} className="text-sm text-muted-foreground">
          <span className="font-medium text-foreground">{item.label}</span>{" "}
          {item.value == null
            ? "—"
            : item.format === "percent"
              ? `${formatRaw(item.value)}%`
              : formatRaw(item.value)}{" "}
          — {item.description} — {t("scoring.context_only")}
        </p>
      ))}

      <Calculation detail={detail} />
    </div>
  );
}

function ChangeBlock({ detail }: { detail: ScoreDetail }) {
  const { t } = useTranslation();
  const change = detail.person.change;
  if (!change) return null;
  const wasById = new Map(change.pillars.map((pillar) => [pillar.id, pillar]));
  return (
    <section className="rounded-xl border p-5">
      <h2 className="font-medium">
        {t("scoring.whats_changed")}{" "}
        <span className="font-normal text-muted-foreground">
          {detail.compare_from && detail.compare_to
            ? periodLabel(detail.compare_from, detail.compare_to)
            : periodLabel(detail.from, detail.to)}
        </span>
      </h2>
      <div className="mt-3 grid gap-3 sm:grid-cols-3">
        <Stat
          label={t("scoring.total")}
          value={change.total}
          note={`${change.was} → ${change.now}`}
        />
        {change.from_team != null ? (
          <Stat
            label={t("scoring.from_team")}
            value={change.from_team}
            note={t("scoring.ranking_shifted")}
            info={t("scoring.from_team_info", { name: detail.person.name })}
          />
        ) : null}
        {change.from_you != null ? (
          <Stat
            label={t("scoring.from_person", { name: detail.person.name })}
            value={change.from_you}
            note={t("scoring.numbers_moved")}
            info={t("scoring.from_person_info", { name: detail.person.name })}
          />
        ) : null}
      </div>
      <table className="mt-4 w-full text-sm">
        <thead className="text-left text-muted-foreground">
          <tr>
            <th className="py-1 font-medium">{t("scoring.pillar")}</th>
            <th className="py-1 font-medium">{t("scoring.points_was")}</th>
            <th className="py-1 font-medium">{t("scoring.now")}</th>
            <th className="py-1 font-medium">{t("scoring.delta")}</th>
          </tr>
        </thead>
        <tbody>
          {detail.person.pillars.map((pillar) => {
            const was = wasById.get(pillar.id);
            return (
              <tr key={pillar.id} className="border-t">
                <td className="py-2">
                  {pillar.label}
                  <span className="ml-2 text-muted-foreground">
                    {pillar.weight}%
                  </span>
                </td>
                <td className="tabular-nums">{was?.was ?? "—"}</td>
                <td className="tabular-nums">{pillar.points}</td>
                <td className={cn("tabular-nums", tone(was?.delta ?? null))}>
                  {signed(was?.delta ?? null)}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </section>
  );
}

function Stat({
  label,
  value,
  note,
  info,
}: {
  label: string;
  value: number | null;
  note: string;
  info?: string;
}) {
  return (
    <div className="rounded-lg bg-muted/40 p-3">
      <p className="flex items-center gap-1 text-xs text-muted-foreground">
        {label}
        {info ? <InfoTip title={label} body={info} /> : null}
      </p>
      <p className={cn("text-2xl font-semibold tabular-nums", tone(value))}>
        {signed(value)}
      </p>
      <p className="text-xs text-muted-foreground">{note}</p>
    </div>
  );
}

function BandBar({
  score,
  bands,
}: {
  score: number | null;
  bands: Array<{ id: string; label: string; min: number }>;
}) {
  return (
    <div className="mt-4">
      <div className="relative h-3 overflow-hidden rounded-full bg-muted">
        <div className="absolute inset-0 bg-gradient-to-r from-red-600 via-amber-400 to-emerald-700" />
        {score != null ? (
          <span
            className="absolute top-0 h-full w-0.5 bg-white"
            style={{ left: `${Math.min(100, Math.max(0, score))}%` }}
          />
        ) : null}
      </div>
      <div className={cn("mt-1 flex", TEXT_EYEBROW)}>
        {bands.map((band, index) => {
          const next = bands[index + 1]?.min ?? 100;
          return (
            <span
              key={band.id}
              className="truncate"
              title={band.label}
              style={{ width: `${next - band.min}%` }}
            >
              {band.label}
            </span>
          );
        })}
      </div>
    </div>
  );
}

function bandClass(bands: Array<{ id: string }>, id: string): string {
  const index = bands.findIndex((band) => band.id === id);
  if (index < 0 || bands.length <= 1) return BAND_RAMP[1] ?? "bg-muted";
  const slot = Math.round(
    (index / (bands.length - 1)) * (BAND_RAMP.length - 1)
  );
  return BAND_RAMP[slot] ?? "bg-muted";
}

function SortHead({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <th className="px-3 py-2 font-medium">
      <button type="button" className="hover:underline" onClick={onClick}>
        {label}
      </button>
    </th>
  );
}

function InfoTip({ title, body }: { title: string; body: string }) {
  const { t } = useTranslation();
  return (
    <Popover>
      <PopoverTrigger
        render={
          <button
            type="button"
            aria-label={t("metrics_view.about_metric", { label: title })}
            className="shrink-0 cursor-pointer rounded-full text-muted-foreground hover:text-foreground"
          />
        }
      >
        <Info className="size-3.5" aria-hidden />
      </PopoverTrigger>
      <PopoverContent align="start" className="w-72 gap-2 p-3">
        <PopoverTitle className={TEXT_NAME}>{title}</PopoverTitle>
        <PopoverDescription className={TEXT_BODY}>{body}</PopoverDescription>
        <p className={cn(TEXT_BODY, "text-muted-foreground")}>
          {t("scoring.split_info")}
        </p>
      </PopoverContent>
    </Popover>
  );
}

function Calculation({ detail }: { detail: ScoreDetail }) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const subject = detail.person;
  const version = detail.scoring_version;

  function parts(factors: ScoreFactor[]): string {
    const weighted = factors.every((factor) => factor.weight != null);
    const total = factors.reduce(
      (sum, factor) => sum + (factor.weight ?? 0),
      0
    );
    return factors
      .map((factor) => {
        const percentile = Math.round(factor.percentile);
        if (!weighted || total === 0) {
          return t("scoring.formula.part_unweighted", {
            label: factor.label,
            percentile,
          });
        }
        const share = Math.round(((factor.weight ?? 0) / total) * 100);
        return t("scoring.formula.part", {
          share,
          label: factor.label,
          percentile,
        });
      })
      .join(" + ");
  }

  function factorLine(factor: ScoreFactor): string {
    const value = `${formatRaw(factor.raw)} ${factor.unit ?? ""}`.trim();
    const percentile = Math.round(factor.percentile);
    if (factor.direction == null) {
      return t("scoring.formula.factor_plain", {
        label: factor.label,
        value,
        percentile,
      });
    }
    return t("scoring.formula.factor", {
      label: factor.label,
      value,
      direction: t(`scoring.formula.${factor.direction}`),
      percentile,
    });
  }

  return (
    <section className="rounded-xl border p-5">
      <button
        type="button"
        aria-expanded={expanded}
        className="flex w-full cursor-pointer items-center gap-2 text-left font-medium"
        onClick={() => setExpanded((current) => !current)}
      >
        <ChevronRight
          aria-hidden
          className={cn(
            "size-4 shrink-0 text-muted-foreground transition-transform",
            expanded && "rotate-90"
          )}
        />
        {t("scoring.formula.toggle")}
      </button>
      {expanded ? (
        <div className="mt-3 flex flex-col gap-3">
          <p className={cn(TEXT_BODY, "text-muted-foreground")}>
            {detail.config_version == null
              ? t("scoring.formula.default_config", { version })
              : t("scoring.formula.config", {
                  version,
                  config: detail.config_version,
                })}
          </p>
          {subject.scored && subject.score != null ? (
            <div className={cn(TEXT_BODY, "flex flex-col gap-2 tabular-nums")}>
              <p className="font-medium">
                {t("scoring.formula.score", {
                  sum: subject.pillars
                    .map((pillar) => pillar.points)
                    .join(" + "),
                  score: subject.score,
                })}
              </p>
              {subject.pillars.map((pillar) => (
                <div key={pillar.id}>
                  <p>
                    {t("scoring.formula.pillar", {
                      label: pillar.label,
                      weight: pillar.weight,
                      level: pillar.level,
                      points: pillar.points,
                    })}
                  </p>
                  <p className="pl-3 text-muted-foreground">
                    {t("scoring.formula.level", {
                      level: pillar.level,
                      parts: parts(pillar.factors),
                    })}
                  </p>
                  {pillar.factors.map((factor) => (
                    <p key={factor.id} className="pl-3 text-muted-foreground">
                      {factorLine(factor)}
                    </p>
                  ))}
                </div>
              ))}
            </div>
          ) : null}
          <ul className={cn(TEXT_BODY, "list-disc pl-4 text-muted-foreground")}>
            <li>{t("scoring.formula.percentile_rule")}</li>
            {detail.winsor_low != null && detail.winsor_high != null ? (
              <li>
                {t("scoring.formula.clip_rule", {
                  low: detail.winsor_low,
                  high: detail.winsor_high,
                })}
              </li>
            ) : null}
            <li>{t("scoring.formula.level_rule")}</li>
            <li>{t("scoring.formula.rounding_rule")}</li>
          </ul>
        </div>
      ) : null}
    </section>
  );
}

function Status({ label, labelKey }: { label?: string; labelKey?: string }) {
  const { t } = useTranslation();
  return (
    <p className="p-8 text-sm text-muted-foreground">
      {labelKey ? t(labelKey) : label}
    </p>
  );
}

function sortRows(
  rows: ScoreRow[],
  sort: { key: SortKey; dir: 1 | -1 }
): ScoreRow[] {
  const copy = [...rows];
  copy.sort((left, right) => {
    if (sort.key === "name")
      return sort.dir * left.name.localeCompare(right.name);
    const a = numberOf(left, sort.key);
    const b = numberOf(right, sort.key);
    if (a == null && b == null) return left.name.localeCompare(right.name);
    if (a == null) return 1;
    if (b == null) return -1;
    if (a !== b) return sort.dir * (a - b);
    return left.name.localeCompare(right.name);
  });
  return copy;
}

function numberOf(row: ScoreRow, key: SortKey): number | null {
  if (key.startsWith("pillar:"))
    return pointsOf(row, key.slice("pillar:".length));
  if (key === "score") return row.score;
  if (key === "rank") return row.rank;
  if (key === "delta") return row.delta;
  return null;
}

function pointsOf(row: ScoreRow, id: string): number | null {
  return row.pillars.find((pillar) => pillar.id === id)?.points ?? null;
}

function signed(value: number | null): string {
  if (value == null) return "—";
  if (value > 0) return `+${value}`;
  return String(value);
}

function tone(value: number | null | undefined): string {
  if (value == null || value === 0) return "";
  return value > 0 ? "text-success" : "text-destructive";
}

function formatRaw(value: number): string {
  if (Number.isInteger(value)) return String(value);
  return value.toFixed(2);
}

function periodLabel(from: string, to: string): string {
  return formatRange(from, dayBefore(to));
}

function dayBefore(iso: string): string {
  const date = new Date(`${iso}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() - 1);
  return date.toISOString().slice(0, 10);
}
