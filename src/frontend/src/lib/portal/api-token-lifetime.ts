import type { ApiTokenEntry } from "@/api/api-tokens-client";

export const MAX_LIFETIME_DAYS = 365;
export const EXPIRING_SOON_DAYS = 7;
export const LIFETIME_PRESET_DAYS = [7, 30, 90, 180, 365] as const;

const DAY_MS = 86_400_000;

export type LifetimeChoice =
  | { kind: "preset"; days: (typeof LIFETIME_PRESET_DAYS)[number] }
  | { kind: "custom"; date: string };

export type TokenStanding =
  | { kind: "active" }
  | { kind: "expiring"; days: number }
  | { kind: "expired" }
  | { kind: "revoked" };

function startOfLocalDay(date: Date): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate());
}

function addLocalDays(date: Date, days: number): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);
}

export function toInputDate(date: Date): string {
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${month}-${day}`;
}

export function customDateBounds(now: Date): { min: string; max: string } {
  const today = startOfLocalDay(now);
  return {
    min: toInputDate(addLocalDays(today, 1)),
    max: toInputDate(addLocalDays(today, MAX_LIFETIME_DAYS)),
  };
}

function parseInputDate(value: string): Date | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (match === null) return null;

  const [, year, month, day] = match.map(Number);
  const date = new Date(year, month - 1, day);
  if (date.getMonth() !== month - 1 || date.getDate() !== day) return null;
  return date;
}

export function lifetimeDays(choice: LifetimeChoice, now: Date): number | null {
  if (choice.kind === "preset") return choice.days;

  const bounds = customDateBounds(now);
  if (choice.date < bounds.min || choice.date > bounds.max) return null;
  const date = parseInputDate(choice.date);
  if (date === null) return null;

  const days = Math.ceil((date.getTime() - now.getTime()) / DAY_MS);
  return Math.min(Math.max(days, 1), MAX_LIFETIME_DAYS);
}

export function expiryAfter(days: number, now: Date): Date {
  return new Date(now.getTime() + days * DAY_MS);
}

export function tokenStanding(entry: ApiTokenEntry, now: Date): TokenStanding {
  switch (entry.status) {
    case "revoked":
      return { kind: "revoked" };
    case "expired":
      return { kind: "expired" };
    case "active": {
      const leftMs = Date.parse(entry.expires_at) - now.getTime();
      if (leftMs <= 0) return { kind: "expired" };
      const days = Math.ceil(leftMs / DAY_MS);
      return days <= EXPIRING_SOON_DAYS
        ? { kind: "expiring", days }
        : { kind: "active" };
    }
  }
}
