import { useQuery, type UseQueryResult } from "@tanstack/react-query";

import { fetchRelease, type InsightRelease } from "@/api/release-client";

export function useRelease(): UseQueryResult<InsightRelease | null> {
  return useQuery({
    queryKey: ["release"],
    queryFn: fetchRelease,
    staleTime: Infinity,
    retry: false,
  });
}
