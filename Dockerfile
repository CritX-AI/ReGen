FROM mirror.gcr.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
ARG REVISION
ARG VERSION
LABEL org.opencontainers.image.source="https://github.com/CritX-AI/ReGen" \
      org.opencontainers.image.revision="$REVISION" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.title="ReGen" \
      org.opencontainers.image.description="Full ReGen document transformation CLI" \
      org.opencontainers.image.url="https://regen.critx.ai/"
COPY payload/ /opt/regen/
ENV PATH="/opt/regen:${PATH}"
WORKDIR /work
USER 65532:65532
ENTRYPOINT ["regen"]
CMD ["--help"]
