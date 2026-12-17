{% set evidence = ref('ci_metric_evidence') %}

SELECT
    countIf(name = 'record_label' AND type = 'String') AS valid_label,
    countIf(name = 'details' AND type = 'Map(String, String)') AS valid_details
FROM system.columns
WHERE database = '{{ evidence.schema }}'
  AND table = '{{ evidence.identifier }}'
HAVING valid_label != 1 OR valid_details != 1
