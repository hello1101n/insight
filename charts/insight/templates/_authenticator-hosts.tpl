{{/*
==============================================================================
 AUTHENTICATOR HOST PER TENANT (#4456)
==============================================================================
insight.authenticatorHosts returns the authenticator idp.hosts map as JSON:
one entry per keycloakConfig.tenants entry, keyed by the tenant host without
its port. Each entry names the issuer of the tenant realm, the callback on the
tenant host and the tenant UUID. The authenticator refuses a sign-in whose
token tenant is not the tenant of the host. Empty map: no tenants.
*/}}
{{- define "insight.authenticatorHosts" -}}
{{- $tenants := include "insight.keycloakTenants" . | fromYamlArray -}}
{{- $hosts := dict -}}
{{- if $tenants -}}
{{- $kcPath := (urlParse (tpl (required "keycloak.hostname is required: each tenant realm serves its issuer on the tenant host under its path" .Values.keycloak.hostname) .)).path -}}
{{- range $i, $t := $tenants -}}
  {{- $at := printf "keycloakConfig.tenants[%d]" $i -}}
  {{- $key := regexReplaceAll ":[0-9]+$" $t.host "" -}}
  {{- if hasKey $hosts $key -}}
    {{- fail (printf "%s.host %q has the host name of another tenant: the authenticator selects the tenant by host name, without the port." $at $t.host) -}}
  {{- end -}}
  {{- $entry := dict
        "issuer_url" (printf "https://%s%s/realms/%s" $t.host $kcPath $t.realm)
        "client_id" "insight-authenticator"
        "redirect_uri" (printf "https://%s/auth/callback" $t.host)
        "tenant_id" $t.tenantId -}}
  {{- $secretEnv := $t.clientSecretEnv | default "INSIGHT_AUTHENTICATOR_CLIENT_SECRET" -}}
  {{- if ne $secretEnv "INSIGHT_AUTHENTICATOR_CLIENT_SECRET" -}}
    {{- $fromSecret := false -}}
    {{- range $e := $.Values.authenticator.extraEnv | default list -}}
      {{- if and (eq $e.name $secretEnv) (dig "valueFrom" "secretKeyRef" "name" "" $e) -}}
        {{- $fromSecret = true -}}
      {{- end -}}
    {{- end -}}
    {{- if not $fromSecret -}}
      {{- fail (printf "%s.clientSecretEnv is %s: add it to authenticator.extraEnv with valueFrom.secretKeyRef, from the Secret that keycloakConfig reads it from." $at $secretEnv) -}}
    {{- end -}}
    {{- $_ := set $entry "client_secret_env" $secretEnv -}}
  {{- end -}}
  {{- $_ := set $hosts $key $entry -}}
{{- end -}}
{{- end -}}
{{- toJson $hosts -}}
{{- end -}}

{{/*
insight.authenticatorCsrfOrigins returns authenticator.csrfOrigins plus the
origin of each tenant host, space-separated. The authenticator accepts the
origin of a tenant host on that host only.
*/}}
{{- define "insight.authenticatorCsrfOrigins" -}}
{{- $origins := .Values.authenticator.csrfOrigins | default list -}}
{{- range $t := include "insight.keycloakTenants" . | fromYamlArray -}}
  {{- $origins = append $origins (printf "https://%s" $t.host) -}}
{{- end -}}
{{- $origins | uniq | join " " -}}
{{- end -}}

{{/*
insight.validateTenantRoutes fails the render when a tenant host is not a
hostname of the gateway or Keycloak route (exact, or under a "*." wildcard).
A route without hostnames serves every host.
*/}}
{{- define "insight.validateTenantRoutes" -}}
{{- $tenants := include "insight.keycloakTenants" . | fromYamlArray -}}
{{- range $chart := list "gateway" "keycloak" -}}
  {{- $route := (get $.Values $chart | default dict).route | default dict -}}
  {{- $routeHosts := concat (compact (list $route.host)) ($route.hosts | default list) -}}
  {{- if and $route.enabled $routeHosts -}}
    {{- range $i, $t := $tenants -}}
      {{- $name := regexReplaceAll ":[0-9]+$" $t.host "" -}}
      {{- $served := false -}}
      {{- range $h := $routeHosts -}}
        {{- if or (eq $h $name) (and (hasPrefix "*." $h) (hasSuffix (trimPrefix "*" $h) $name)) -}}
          {{- $served = true -}}
        {{- end -}}
      {{- end -}}
      {{- if not $served -}}
        {{- fail (printf "keycloakConfig.tenants[%d].host %q is not a hostname of %s.route (host, hosts): add it or a \"*.\" wildcard that covers it." $i $t.host $chart) -}}
      {{- end -}}
    {{- end -}}
  {{- end -}}
{{- end -}}
{{- end -}}
