import { createFileRoute } from "@tanstack/react-router";

import { PeopleView } from "@/components/portal/people-view";
import { teamViewItem } from "@/lib/portal/nav-model";
import { usePortalShowPlanned } from "@/lib/portal/portal-store";

export const Route = createFileRoute("/_shell/people/$person/team/")({
  staticData: { zone: "people" },
  component: TeamPage,
});

function TeamPage() {
  const { person } = Route.useParams();
  const showPlanned = usePortalShowPlanned();
  return <PeopleView person={person} item={teamViewItem("roster", showPlanned)} />;
}
