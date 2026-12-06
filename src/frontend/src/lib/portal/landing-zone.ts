import {
  ZONES_FOR_EVERYONE,
  zoneById,
  zoneIsPlanned,
} from "@/lib/portal/nav-model";
import {
  navPolicy,
  zoneHidden,
  type InstanceNavPolicy,
} from "@/lib/portal/nav-policy";

export type LandingDecision =
  { kind: "wait" } | { kind: "keep" } | { kind: "reset" };

const OWN_PEOPLE_PAGES: ReadonlySet<string> = new Set(["metrics", "scoring"]);

export function landingDecision(args: {
  zone: string | null;
  mgrPending: boolean;
  canSeeOthers: boolean;
  adminPending: boolean;
  isAdmin: boolean;
  homeShown: boolean;
  ownPage?: boolean;
  peopleItem?: string | null;
}): LandingDecision {
  const {
    zone,
    mgrPending,
    canSeeOthers,
    adminPending,
    isAdmin,
    homeShown,
    ownPage,
    peopleItem,
  } = args;

  if (zone === "overview" && !homeShown) return { kind: "reset" };
  // INVARIANT: an IC keeps Metrics view and Work profiles. The team roll-up waits for reach.
  const ownPeoplePage =
    zone === "people" &&
    ownPage &&
    peopleItem != null &&
    OWN_PEOPLE_PAGES.has(peopleItem);
  if (ownPeoplePage || zone == null || ZONES_FOR_EVERYONE.has(zone)) {
    return { kind: "keep" };
  }
  if (mgrPending) return { kind: "wait" };
  if (canSeeOthers) return { kind: "keep" };

  if (zone === "manage") {
    if (adminPending) return { kind: "wait" };
    return isAdmin ? { kind: "keep" } : { kind: "reset" };
  }
  return { kind: "reset" };
}

export function bareLandingZone(
  showPlanned: boolean,
  policy: InstanceNavPolicy = navPolicy()
): "overview" | "person" {
  const home = zoneById("overview");
  const homeShown =
    home !== undefined &&
    !zoneHidden(home.id, policy) &&
    (!zoneIsPlanned(home, policy) || showPlanned);
  return homeShown ? "overview" : "person";
}
