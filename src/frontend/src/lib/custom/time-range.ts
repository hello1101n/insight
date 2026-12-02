import { parseISOCalendarDate } from "@/api/period-to-date-range";

export interface RangePreset {
  token: string;
  label: string;
  short: string;
}

export const RANGE_PRESETS: readonly RangePreset[] = [
  { token: "PDC", label: "Yesterday", short: "Yday" },
  { token: "P7D", label: "Last 7 days", short: "7d" },
  { token: "P30D", label: "Last 30 days", short: "30d" },
  { token: "PMC", label: "Last month", short: "Month" },
  { token: "PQC", label: "Last quarter", short: "Qtr" },
  { token: "P1Y", label: "Last 365 days", short: "1y" },
  { token: "inf", label: "All time", short: "All" },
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

export type Grain = "hour" | "day" | "week" | "month";

export interface RangeWindow {
  from?: number;
  to: number;
  grain: Grain;
}

const PRESET_GRAINS = new Map<string, Grain>([
  ["PDC", "hour"],
  ["P7D", "day"],
  ["P30D", "day"],
  ["PMC", "day"],
  ["PQC", "week"],
  ["P1Y", "month"],
  ["inf", "month"],
]);

const HOUR_MS = 3_600_000;
const DAY_MS = 86_400_000;
const WEEK_MS = 7 * DAY_MS;

// INVARIANT: this mirrors the bucket grain that insight-v3-core picks for a range, in domain/query/time_window.rs.
export function bucketGrain(range: string): Grain | undefined {
  const preset = PRESET_GRAINS.get(range);
  if (preset) return preset;

  const interval = toInterval(range);
  if (!interval) return undefined;

  const days = (Date.parse(interval.to) - Date.parse(interval.from)) / DAY_MS;
  if (days === 1) return "hour";
  if (days <= 31) return "day";
  return days <= 92 ? "week" : "month";
}

export function dailyBuckets(range: string | undefined): boolean {
  return range !== undefined && bucketGrain(range) === "day";
}

const monthStart = (instant: number, monthsLater = 0) => {
  const date = new Date(instant);
  return Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + monthsLater, 1);
};

// INVARIANT: this mirrors bucket_expression in insight-v3-core domain/query/metric_query/clock.rs: UTC, and a week starts on Monday.
export function bucketStart(instant: number, grain: Grain): number {
  const day = Math.floor(instant / DAY_MS) * DAY_MS;
  switch (grain) {
    case "hour":
      return Math.floor(instant / HOUR_MS) * HOUR_MS;
    case "day":
      return day;
    case "week":
      return day - ((new Date(day).getUTCDay() + 6) % 7) * DAY_MS;
    case "month":
      return monthStart(instant);
  }
}

export function nextBucket(start: number, grain: Grain): number {
  switch (grain) {
    case "hour":
      return start + HOUR_MS;
    case "day":
      return start + DAY_MS;
    case "week":
      return start + WEEK_MS;
    case "month":
      return monthStart(start, 1);
  }
}

// INVARIANT: this mirrors the bounds that insight-v3-core resolves for a range at `now`, in domain/query/time_window.rs.
export function rangeWindow(
  range: string,
  now: number
): RangeWindow | undefined {
  const grain = bucketGrain(range);
  if (!grain) return undefined;

  const interval = toInterval(range);
  if (interval) {
    return {
      from: Date.parse(interval.from),
      to: Date.parse(interval.to),
      grain,
    };
  }

  const today = bucketStart(now, "day");
  const month = monthStart(now);
  const quarter = monthStart(now, -(new Date(now).getUTCMonth() % 3));
  switch (range) {
    case "PDC":
      return { from: today - DAY_MS, to: today, grain };
    case "P7D":
      return { from: now - 7 * DAY_MS, to: now, grain };
    case "P30D":
      return { from: now - 30 * DAY_MS, to: now, grain };
    case "PMC":
      return { from: monthStart(month, -1), to: month, grain };
    case "PQC":
      return { from: monthStart(quarter, -3), to: quarter, grain };
    case "P1Y":
      return { from: now - 365 * DAY_MS, to: now, grain };
    default:
      return { to: now, grain };
  }
}
