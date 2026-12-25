<!-- SPDX-License-Identifier: Apache-2.0 -->
# Choose a task on the map

Start at **What ReGen does** for a worked conversion, and review **Assumptions of use** before installing or running commands on untrusted files. If you already have a converted file or deployment stack, jump directly to **Check and trace** or **Deployment and orchestration**.

## Guide stations

**Transform**

- [What ReGen does](../README.md)
- [Choose a task on the map](map.md)
- [Assumptions of use](assumptions.md)
- [Getting started: installing ReGen](start.md)
- [Convert between formats](convert.md)

**Check and trace**

- [Check round trip, coverage and reversibility](verify.md)
- [Trace a result to its source](trace.md)
- [Import a tool report](report-mapping.md)

**Deployment and orchestration**

- [Transform and rebuild deployments](deployment.md)
- [Compare projections and derive policies](deployment-audit.md)
- [Plan startup waves](orchestration.md)

**Diagrams**

- [Draw and exchange diagrams](diagrams.md), including [Mermaid and PlantUML](diagrams.md#support-matrix)
- [Explore diagram layouts](diagram-layouts.md)
- [Styling diagrams](diagram-styling.md)

**Requirements**

- [Import a specification](requirement-set.md)
- [Convert and check requirements](requirements.md)
- [Turn a specification into a model](model.md)
- [Building assurance cases](assurance-cases.md)

**Site Rendering**

- [Build a site from template and contents](site.md)
- [Rendering standalone reports](report.md)
- [Write a guide in Markdown](documentation.md)
- [Edit from the browser](edit-from-browser.md)

**Inside ReGen**

- [Architecture: crates and data flow](architecture.md)
- [Crates: purpose, design and use](crates.md)
- [Feature sets: choose a build](features.md)
- [Format profiles: what ReGen reads](formats.md)
- [Metrics: what ReGen counts](metrics.md)
- [Adapters: add a format](adapters.md)
- [Integrate ReGen into third-party tooling](integration.md)
- [Design decisions and trade-offs](decisions.md), including [intermediate representations and `--via` chains](decisions.md#intermediate-representations)
- [Qualification and testing](qualification.md), including [ReGen’s assurance case](qualification.md#read-the-assurance-case)

**Look up**

- [Command reference](reference.md)
- [Changelog](../CHANGELOG.md)
- [Glossary](glossary.md)
- [Licenses and notices](license.md)

## Before you start

You can explore every figure and trace in this guide without installing anything. Before running commands on external inputs, check [Assumptions of use](assumptions.md), then [install ReGen](start.md) and inspect `regen capabilities` for the formats enabled in your build.

## For coding agents and integrators

- [Tuning size limits](agents/workload-size.md): identify the budget that stopped a job and decide whether to raise it or split the input.
- [Agents: start here](agents/README.md): look up CLI, MCP, and Rust library contracts by task.
