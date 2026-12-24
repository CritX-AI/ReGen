class workload_stack {
  podman::container { 'reviewer':
    image   => 'registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
    command => ['inspect', '--mode=offline', '--limit=2'],
    env     => { 'PUBLIC_LEVEL' => 'info', 'PUBLIC_REGION' => 'eu-test' },
    restart => 'no',
    labels  => { 'io.critx.workload' => 'reviewer' },
  }
}
