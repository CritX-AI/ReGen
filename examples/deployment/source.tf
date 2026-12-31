terraform {
  required_providers {
    docker = {
      source  = "kreuzwerker/docker"
      version = ">= 3.0.0"
    }
  }
}

resource "docker_container" "reviewer" {
  name    = "reviewer"
  image   = "registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
  command = ["inspect", "--mode=offline", "--limit=2"]
  restart = "no"
  env     = ["PUBLIC_LEVEL=info", "PUBLIC_REGION=eu-test"]

  labels {
    label = "io.critx.workload"
    value = "reviewer"
  }
}
