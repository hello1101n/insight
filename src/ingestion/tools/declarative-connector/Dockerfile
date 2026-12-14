# INVARIANT: this default matches the major-7 row in
# deploy/gitops/environments/local/airbyte-manifest-versions.sql.
ARG BASE_IMAGE=airbyte/source-declarative-manifest:7.27.0@sha256:b68768a6ef880500de7b3b228f60045126e45b0f336e0bc6ff8a361d95162f69
FROM ${BASE_IMAGE}
ARG AIRBYTE_COMMAND=source-declarative-manifest
ENV AIRBYTE_COMMAND=${AIRBYTE_COMMAND}

COPY entrypoint.sh /usr/local/bin/airbyte_entrypoint.sh

# Every mount this image is given is read-only and its output goes to stdout,
# so it needs no writable path of its own.
USER 1000

ENTRYPOINT ["/bin/sh", "/usr/local/bin/airbyte_entrypoint.sh"]
