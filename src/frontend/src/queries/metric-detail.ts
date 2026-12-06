import { useQuery } from "@tanstack/react-query";

import {
  queryMetricDrilldown,
  type MetricEvidenceSelection,
} from "@/api/metric-drilldown-client";
import { sessionAuthorizationScope } from "@/auth/session-scope";
import { useAuth } from "@/auth/use-auth";
import { retryServerFailureOnce } from "@/queries/retry-server-failure-once";

export function useMetricDetail(
  selection: MetricEvidenceSelection | null | undefined,
  limit: number,
  enabled = true
) {
  const { session } = useAuth();
  const sessionScope = sessionAuthorizationScope(session);
  return useQuery({
    queryKey: ["metric-drilldown", sessionScope, selection, limit],
    queryFn: ({ signal }) => {
      if (!selection) throw new Error("Metric detail selection is missing");
      return queryMetricDrilldown({ ...selection, limit }, signal);
    },
    enabled: enabled && sessionScope != null && selection != null,
    retry: retryServerFailureOnce,
  });
}
