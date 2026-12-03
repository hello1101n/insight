import { parseISOCalendarDate } from "@/api/period-to-date-range";

export type Grain = "hour" | "day" | "week" | "month";

export interface RangePreset {
  token: string;
  label: string;
  short: string;
  grain: Grain;
}

// INVARIANT: each grain mirrors the bucket grain that insight-v3-core picks for the range, in domain/query/time_window.rs.
export const RANGE_PRESETS: readonly RangePreset[] = [
  { token: "PDC", label: "Yesterday", short: "Yday", grain: "hour" },
  { token: "P7D", label: "Last 7 days", short: "7d", grain: "day" },
  { token: "P30D", label: "Last 30 days", short: "30d", grain: "day" },
  { token: "PMC", label: "Last month", short: "Month", grain: "day" },
  { token: "PQC", label: "Last quarter", short: "Qtr", grain: "week" },
  { token: "P1Y", label: "Last 365 days", short: "1y", grain: "month" },
  { token: "inf", label: "All time", short: "All", grain: "month" },
] as const;

const LABELS = new Map(RANGE_PRESETS.map(({ token, label }) => [token, label]));

export interface DateInterval {
  from: string;
  to: string;
}

export function toInterval(token: string): DateInterval | undefined {
  const parts = token.split("/");
  if (parts.length !== 2) return undefined;

  const [from, to] = parts;
  if (!parseISOCalendarDate(from) || !parseISOCalendarDate(to)) return undefined;
  if (from >= to) return undefined;

  return { from, to };
}

export function isRangeToken(token: string): boolean {
  return LABELS.has(token) || toInterval(token) !== undefined;
}

export function rangeLabel(token: string): string {
  const preset = LABELS.get(token);
  if (preset) return preset;

  const interval = toInterval(token);
  return interval ? `${interval.from} – ${interval.to}` : token;
}

export function toRangeToken({ from, to }: DateInterval): string {
  return `${from}/${to}`;
}

const DAY_MS = 86_400_000;

// INVARIANT: this mirrors the bucket grain that insight-v3-core picks for a range, in domain/query/time_window.rs.
export function bucketGrain(range: string): Grain | undefined {
  const preset = RANGE_PRESETS.find(({ token }) => token === range);
  if (preset) return preset.grain;

  const interval = toInterval(range);
  if (!interval) return undefined;

  const days = (Date.parse(interval.to) - Date.parse(interval.from)) / DAY_MS;
  if (days <= 1) return "hour";
  if (days <= 31) return "day";
  if (days <= 92) return "week";
  return "month";
}

export function dailyBuckets(range: string | undefined): boolean {
  return range !== undefined && bucketGrain(range) === "day";
}
