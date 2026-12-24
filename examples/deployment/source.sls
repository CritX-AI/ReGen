reviewer:
  docker_container.running:
    - name: "reviewer"
    - image: "registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    - command:
        - "inspect"
        - "--mode=offline"
        - "--limit=2"
    - environment:
        - "PUBLIC_LEVEL=info"
        - "PUBLIC_REGION=eu-test"
    - restart_policy: "no"
    - labels:
        io.critx.workload: "reviewer"
