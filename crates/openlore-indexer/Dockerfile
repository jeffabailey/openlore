# openlore-indexer runtime image (indexer-deployment DV-IXD-1; devops/ci-cd-pipeline.md §3.2).
#
# RUNTIME ONLY: no build stage, no compiler. CI (ci.yml `indexer-build`) compiles the arm64
# binaries inside a rust:1-bookworm job container (same digest pin as `review-app-build`), so
# they need no glibc newer than 2.36 (debian13 has 2.41), then builds this file with a context
# holding just them:
#
#   docker buildx build --platform linux/arm64 -f crates/openlore-indexer/Dockerfile <dir-with-binaries>
#
# One digest serves the host and Lambda (D-STZ-24): the ENTRYPOINT stays the host's, and each
# Lambda function sets image_config.entry_point and command.
#
# The base is pinned by index digest, the same pin as the review app; bump both deliberately
# (trivy gates every build).
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd

LABEL org.opencontainers.image.source="https://github.com/jeffabailey/openlore" \
      org.opencontainers.image.title="openlore-indexer" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      org.openlore.indexer.lambda-root="1"

COPY --chmod=0555 openlore-indexer openlore-indexer-lambda /usr/local/bin/

# Lambda's uid cannot read the base image's /home/nonroot; compose uses absolute paths.
WORKDIR /

# distroless nonroot = 65532:65532; the host's /pds/indexer/data is owned by it and
# /pds/indexer/config is mounted read-only.
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/openlore-indexer"]
CMD ["serve"]
