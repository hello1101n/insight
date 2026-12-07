{{- define "insight-analytics.fullname" -}}
{{ .Release.Name }}-analytics
{{- end }}

{{- define "insight-analytics.labels" -}}
app.kubernetes.io/name: analytics
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{- define "insight-analytics.selectorLabels" -}}
app.kubernetes.io/name: analytics
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{/* The service's own ClickHouse login, read by secretKeyRef: a change of user
     or Secret changes the pod template, so the pods roll. Empty user renders
     nothing, and the config Secret keeps the login. */}}
{{- define "insight-analytics.clickhouseLoginEnv" -}}
{{- with .Values.clickhouseLogin }}
{{- if .user }}
- name: APP__gears__analytics__config__clickhouse_user
  value: {{ .user | quote }}
- name: APP__gears__analytics__config__clickhouse_password
  valueFrom:
    secretKeyRef:
      name: {{ required "clickhouseLogin.passwordSecret is required with clickhouseLogin.user" .passwordSecret | quote }}
      key: {{ required "clickhouseLogin.passwordKey is required with clickhouseLogin.user" .passwordKey | quote }}
{{- end }}
{{- end }}
{{- end }}
