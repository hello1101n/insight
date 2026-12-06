import { useQuery } from "@tanstack/react-query";

import { fetchScoreDetail, fetchScoreList } from "@/api/scoring-client";

export function useScoreList(cohortId?: string) {
  return useQuery({
    queryKey: ["scoring", "list", cohortId ?? "all"],
    queryFn: () => fetchScoreList(cohortId),
  });
}

export function useScoreDetail(personId: string | undefined) {
  return useQuery({
    queryKey: ["scoring", "detail", personId],
    queryFn: () => fetchScoreDetail(personId ?? ""),
    enabled: Boolean(personId),
  });
}
