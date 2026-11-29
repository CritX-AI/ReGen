// SPDX-License-Identifier: Apache-2.0
import { closed, need, uint, text, sha256, decode } from './data.mjs';
export const ORIGIN = 'https://regen.invalid';
export const CONFIG_KEYS = ['format', 'entry', 'resources', 'viewport', 'environment', 'targets', 'animations', 'sample_ms', 'readiness', 'script_mode', 'font_policy', 'outputs'];
const RESOURCE_KEYS = ['path', 'artifact_id', 'kind', 'media_type', 'bytes', 'sha256'];
export function resourcePath(path) {
  text(path, 256); need(/^\/[A-Za-z0-9_./-]+$/.test(path) && !path.includes('//') && !path.split('/').some(p => p === '.' || p === '..'), 'resource_path'); return path;
}
export function validateConfig(config, invocation, bodies, limits) {
  closed(config, CONFIG_KEYS); need(config.format === 'regen.browser-config/1', 'config_version'); resourcePath(config.entry);
  closed(config.viewport, ['width', 'height', 'device_scale']);
  uint(config.viewport.width, 4096, 1); uint(config.viewport.height, 4096, 1);
  need([1, 2].includes(config.viewport.device_scale), 'device_scale');
  closed(config.environment, ['browser', 'runtime', 'locale', 'timezone', 'color_scheme', 'reduced_motion']);
  closed(config.environment.browser, ['product', 'revision', 'protocolVersion', 'jsVersion']);
  for (const value of Object.values(config.environment.browser)) text(value, 256);
  text(config.environment.runtime, 64); need(/^[A-Za-z0-9_-]{1,32}$/.test(config.environment.locale), 'locale');
  need(/^[A-Za-z_+/-]{1,64}$/.test(config.environment.timezone), 'timezone');
  need(['light', 'dark'].includes(config.environment.color_scheme) && ['reduce', 'no-preference'].includes(config.environment.reduced_motion), 'media_environment');
  need(['deny', 'declared_external_only'].includes(config.script_mode), 'script_mode');
  need(['supplied_only', 'report_fallback'].includes(config.font_policy), 'font_policy');
  closed(config.readiness, ['condition', 'timeout_ms']); need(config.readiness.condition === 'fonts-images-document', 'readiness_condition');
  uint(config.readiness.timeout_ms, limits.wall_ms, 1); uint(config.sample_ms, 3600000);
  need(Array.isArray(config.resources) && config.resources.length > 0 && config.resources.length <= Math.min(64, limits.resources), 'resource_inventory');
  const resources = new Map(), artifactIds = new Set();
  const supplied = new Map(invocation.resources.resources.map(r => [r.artifact.id, r.artifact]));
  for (const resource of config.resources) {
    closed(resource, RESOURCE_KEYS); resourcePath(resource.path);
    need(!resources.has(resource.path) && !artifactIds.has(resource.artifact_id), 'resource_duplicate');
    need(['document', 'style', 'font', 'image', 'script', 'data'].includes(resource.kind), 'resource_kind');
    text(resource.media_type, 96); need(/^[a-z0-9.+-]+\/[a-z0-9.+-]+$/.test(resource.media_type), 'resource_media');
    need(resource.kind !== 'script' || config.script_mode === 'declared_external_only', 'script_not_selected');
    uint(resource.bytes, Math.min(limits.stream_bytes, 1048576));
    const artifact = supplied.get(resource.artifact_id), body = bodies.get(resource.artifact_id);
    need(artifact && body && artifact.bytes === resource.bytes && artifact.sha256 === resource.sha256 && artifact.media_type === resource.media_type && body.length === resource.bytes && sha256(body) === resource.sha256, 'resource_identity');
    resources.set(resource.path, { ...resource, body }); artifactIds.add(resource.artifact_id);
  }
  need(resources.has(config.entry) && resources.get(config.entry).kind === 'document' && ['text/html', 'image/svg+xml'].includes(resources.get(config.entry).media_type), 'entry_document');
  need(Array.isArray(config.targets) && config.targets.length > 0 && config.targets.length <= 16, 'targets');
  const targetIds = new Set();
  for (const target of config.targets) {
    closed(target, ['id', 'selector', 'properties']); text(target.id, 64); text(target.selector, 256);
    need(/^[A-Za-z][A-Za-z0-9_-]*$/.test(target.id) && !targetIds.has(target.id), 'target_identity'); targetIds.add(target.id);
    need(Array.isArray(target.properties) && target.properties.length <= 32 && new Set(target.properties).size === target.properties.length, 'selected_properties');
    for (const property of target.properties) need(typeof property === 'string' && /^(?:--[A-Za-z0-9_-]+|[a-z][a-z-]{0,63})$/.test(property), 'style_property');
  }
  need(Array.isArray(config.animations) && config.animations.length <= 32, 'animations');
  const animations = new Set();
  for (const animation of config.animations) {
    closed(animation, ['target', 'name']); text(animation.name, 128);
    const key = animation.target + '\0' + animation.name;
    need(targetIds.has(animation.target) && !animations.has(key), 'animation_target'); animations.add(key);
  }
  need(Array.isArray(config.outputs) && config.outputs.length >= 2 && config.outputs.length <= 16, 'outputs');
  const roles = new Set();
  for (const output of config.outputs) {
    closed(output, ['role', 'type', 'target']); text(output.role, 64);
    need(!roles.has(output.role) && ['environment', 'styles', 'png', 'svg'].includes(output.type), 'output_selection'); roles.add(output.role);
    need(['environment', 'styles'].includes(output.type) ? output.target === null : targetIds.has(output.target), 'output_target');
  }
  need(config.outputs.filter(o => o.type === 'environment').length === 1 && config.outputs.filter(o => o.type === 'styles').length === 1, 'required_observations');
  return resources;
}
export function declarations(invocation, bodies, config, limits) {
  const all = invocation.resources.resources.filter(r => r.artifact.role === 'output-declaration').map(r => decode(bodies.get(r.artifact.id), limits.control_bytes));
  need(all.length === config.outputs.length && all.length <= limits.outputs, 'output_declarations');
  return config.outputs.map(output => {
    const found = all.filter(d => d.role === output.role); need(found.length === 1, 'output_declaration_role'); const d = found[0];
    closed(d, ['id', 'role', 'media_type', 'profile', 'kind', 'maximum_bytes']); uint(d.maximum_bytes, limits.stream_bytes);
    need(output.type === 'environment' ? d.kind === 'report' && d.media_type === 'application/json' : d.kind === 'primary_required' && d.media_type === ({ styles: 'application/json', png: 'image/png', svg: 'image/svg+xml' })[output.type], 'output_media_kind');
    need(invocation.expected_outputs.some(e => e.role === d.role && e.kind === d.kind && e.minimum === 1 && e.maximum === 1), 'expected_output');
    return d;
  });
}
