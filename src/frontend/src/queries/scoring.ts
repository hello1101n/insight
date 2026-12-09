import { useQuery } from "@tanstack/react-query";

import { fetchScoreDetail, fetchScoreList } from "@/api/scoring-client";

export function useScoreList(role?: string) {
  return useQuery({
    queryKey: ["scoring", "list", role ?? ""],
    queryFn: () => fetchScoreList(role),
  });
}

export function useScoreDetail(personId: string | undefined, role?: string) {
  return useQuery({
    queryKey: ["scoring", "detail", personId, role ?? ""],
    queryFn: () => fetchScoreDetail(personId ?? "", role),
    enabled: Boolean(personId),
  });
}
