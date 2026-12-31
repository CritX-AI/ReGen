# frozen_string_literal: true

docker_container 'reviewer' do
  image 'registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef'
  command ['inspect', '--mode=offline', '--limit=2']
  env ['PUBLIC_LEVEL=info', 'PUBLIC_REGION=eu-test']
  restart_policy 'no'
  labels({ 'io.critx.workload' => 'reviewer' })
  action :run
end
