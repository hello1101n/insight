{{- define "insight-v3-core.fullname" -}}
{{ .Release.Name }}-v3-core
{{- end }}

{{- define "insight-v3-core.labels" -}}
app.kubernetes.io/name: insight-v3-core
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{- define "insight-v3-core.selectorLabels" -}}
app.kubernetes.io/name: insight-v3-core
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{/* The service's own ClickHouse login, read by secretKeyRef: a change of user
     or Secret changes the pod template, so the pods roll. Empty user renders
     nothing, and the config Secret keeps the login. */}}
{{- define "insight-v3-core.clickhouseLoginEnv" -}}
{{- with .Values.clickhouseLogin }}
{{- if .user }}
- name: APP__gears__insight_v3_core__config__clickhouse_user
  value: {{ .user | quote }}
- name: APP__gears__insight_v3_core__config__clickhouse_password
  valueFrom:
    secretKeyRef:
      name: {{ required "clickhouseLogin.passwordSecret is required with clickhouseLogin.user" .passwordSecret | quote }}
      key: {{ required "clickhouseLogin.passwordKey is required with clickhouseLogin.user" .passwordKey | quote }}
{{- end }}
{{- end }}
{{- end }}
