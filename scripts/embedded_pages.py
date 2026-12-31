# SPDX-License-Identifier: Apache-2.0
"""Build embedded-reader fixtures using native binaries. Print their JSON paths."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

import documentation as docs


def build(binaries, out):
    repo = docs.ROOT
    out.mkdir(parents=True)
    suffix = '.exe' if os.name == 'nt' else ''

    def run(program, *args):
        subprocess.run([binaries / (program + suffix), *args], cwd=out, check=True, stdout=subprocess.DEVNULL)

    set_d = repo / 'examples/transformations/inputs/requirements/projects/set-d'
    model = out / 'set-d-model'
    model.mkdir()
    for name in ('set-d.reqif', 'mapping.json', 'loss.json'):
        shutil.copyfile(set_d / name, model / name)
    subprocess.run([binaries / ('regen' + suffix), 'measure', '--from', 'reqif', '--to', 'sysml',
                    '--input', 'set-d.reqif', '--output', 'measurement', '--destination', 'set-d.sysml',
                    '--trace', '--mapping', 'mapping.json', '--loss', 'loss.json'], cwd=model, check=True, stdout=subprocess.DEVNULL)
    result = subprocess.check_output([binaries / 'examples' / ('coverage_scene' + suffix),
                                      'measurement/regen-trace.json', 'measurement/regen-metrics.json'], cwd=model)
    docs.json_new(out / 'set-d-model.coverage.json', json.loads(result))
    # The embedded reader's existing browser test opens this legacy output name.
    shutil.copyfile(out / 'set-d-model.coverage.json', out / 'satellite-model.coverage.json')

    book = json.loads((repo / 'crates/regen-state/contracts/architecture.json').read_text(encoding='utf-8'))
    # Follow the renderer's layout component into the authored tree example.
    layout = json.loads((repo / 'examples/diagrams/graph/tree.json').read_text(encoding='utf-8'))
    book['views'][1]['nodes'][1]['child'] = layout['root']
    book['views'].extend(layout['views'])
    docs.json_new(out / 'input.json', book)
    run('regen', 'diagram', '--input', 'input.json', '--output', 'architecture', '--json')
    single = dict(layout, views=[dict(layout['views'][0], nodes=layout['views'][0]['nodes'][:1], edges=[], notes=[])])
    docs.json_new(out / 'single.json', single)
    run('regen', 'diagram', '--input', 'single.json', '--output', 'single', '--json')
    # Three standalone examples beside the books above: a one-view figure with a line key, a board, and a
    # figure whose box names are long enough to wrap.
    standalone = []
    for name in ('graph/data-flow', 'structured/kanban', 'graph/publication-ids'):
        stem = name.rsplit('/', 1)[1]
        shutil.copyfile(repo / f'examples/diagrams/{name}.json', out / f'{stem}.json')
        run('regen', 'diagram', '--input', f'{stem}.json', '--output', stem, '--json')
        standalone.append(out / stem / 'index.html')
    # Each selection paints every node and edge. Dense views push the native
    # palette past 4 MiB without making the browser mount hundreds of viewports.
    nodes = [dict(id=f'n{n}', label=f'File {n}') for n in range(32)]
    edges = [{'id': f'e{n}', 'from': f'n{n}', 'to': f'n{n + 1}'} for n in range(31)]
    views = [dict(id=f'v{i}', title=f'Files {i}', description='Files by size.', layout=dict(kind='bubble_graph'),
                  nodes=nodes, edges=edges) for i in range(24)]
    docs.json_new(out / 'bubbles.json', dict(format='regen.diagram/1', id='repo', root='v0', title='Repository',
                                            description='File sizes.', views=views))
    run('regen', 'diagram', '--capacity', 'large', '--input', 'bubbles.json', '--output', 'bubbles', '--json')
    standalone.append(out / 'bubbles/index.html')
    scene = json.loads((repo / 'examples/exploration/viewport.json').read_text(encoding='utf-8'))
    scene['comparisons'] = [dict(id=f'position-{i}', title=f'Position {i}', fields=[
        dict(label='Whole scene', value='Top edge'), dict(label='Crop', value='Left edge')
    ]) for i in range(1, 9)]
    docs.json_new(out / 'scene.json', scene)
    run('examples/exploration_consumer', out / 'scene.json', 'viewport')
    run('examples/exploration_consumer', repo / 'examples/exploration/reading.json', 'reading')
    reading = out / 'reading/index.html'
    page = reading.read_text(encoding='utf-8').replace('<main>', '<main><details><summary>Reading exercise</summary>')
    # Some engines lay out closed details. Exercise a host that does not render the pane at all.
    page = page.replace('<main>', '<style>details:not([open]) > .rge-exploration{display:none}</style><main>')
    reading.write_text(page.replace('</main>', '</details></main>'), encoding='utf-8')
    run('examples/graph_consumer', 'producer')
    run('regen', 'graph', '--input', 'producer/graph/graph-data.json', '--output', 'graph', '--json')
    run('regen', 'init', '--kind', 'report', '--output', 'sources')
    shutil.copyfile(repo / 'examples/build-report/data.json', out / 'sources/report.json')
    run('regen', 'run', '--root', 'sources', '--json')
    (out / 'sources/public').rename(out / 'build-report')

    inputs, stage = out / 'inputs', out / 'manual'
    inputs.mkdir()
    stage.mkdir()
    sources = docs.retain_sources(stage)
    docs.json_new(inputs / 'pages.json', docs.pages()[0])
    settings = docs.guide_settings()
    if settings:
        docs.json_new(inputs / 'guide-settings.json', settings)
    (inputs / 'source-directory.txt').write_text('\n'.join(sources) + '\n', encoding='utf-8')
    run('regen', 'documentation', '--capacity', 'large', *docs.glossary_options(), repo, inputs, stage)
    # A host that chooses Diagram as the case mounts, before its initial fragment is routed.
    case = stage / 'guide/qualification/index.html'
    host = """<script>document.addEventListener('regen:diagram-view',function choose(e){
      const control=e.target.querySelector('[data-case-control="Diagram"]');
      if(control){document.removeEventListener('regen:diagram-view',choose);control.click();}
    });</script>"""
    case.with_name('diagram-host.html').write_text(case.read_text(encoding='utf-8').replace('</head>', host + '</head>', 1), encoding='utf-8')
    # Exercise shell dialects inside the same skin as the authored model example.
    model_page = (stage / 'guide/model/index.html').read_text(encoding='utf-8')
    blocks = r'''<pre id="ps"><code class="language-powershell">Get-ChildItem `
  -Path .
Get-Date</code></pre>
<pre id="batch"><code class="language-bat">echo one ^
  two
echo three^^
echo four</code></pre>
<pre id="plain"><code class="language-text">First line \
Second line</code></pre>
<pre id="prompt"><code class="language-console"><span class="tk-prompt">$</span> echo first \
  second
<span class="tk-out">first second
more output</span>
<span class="tk-prompt">$</span> echo last</code></pre>'''
    (stage / 'guide/model/copy.html').write_text(model_page.replace('</article>', blocks + '</article>'), encoding='utf-8')
    write_hosted(out, stage)
    landing = (stage / 'index.html').read_text(encoding='utf-8')
    fonts = 'guide/assets/regen-fonts.css'
    (stage / 'fonts-blocked.css').write_text((stage / fonts).read_text(encoding='utf-8'), encoding='utf-8')
    # Relative font URLs in this stylesheet resolve outside the guide's asset directory and fail.
    (stage / 'fonts-blocked.html').write_text(landing.replace(fonts, 'fonts-blocked.css'), encoding='utf-8')
    with (out / 'showcase-rows.html').open('xb') as page:
        subprocess.run([binaries / 'examples' / ('showcase_rows' + suffix)], check=True, stdout=page)
    paths = [out / part / 'index.html' for part in ('architecture', 'viewport', 'manual/guide/verify', 'graph', 'build-report', 'reading')]
    return {"pages": [str(path) for path in [*paths, out / 'showcase-rows.html', out / 'single/index.html', *standalone]],
            "binary": str(binaries / ('regen' + suffix))}


def write_hosted(out, stage):
    # Put the native scene and icons in a figure whose box and address belong to the page.
    guide = (stage / 'guide/verify/index.html').read_text(encoding='utf-8')
    start = guide.index('<script type="application/json" data-rgx-scene>')
    scene = guide[start:guide.index('</template>', start) + len('</template>')]
    (out / 'hosted.html').write_text('''<!doctype html><html lang="en"><meta charset="utf-8">
<title>Coverage in a figure</title>
<link rel="stylesheet" href="manual/guide/assets/regen-showcase.css">
<link rel="stylesheet" href="manual/guide/assets/regen-explorer.css">
<style>figure{width:min(100%,60rem);height:26rem;margin:0}figure>.regen-showcase{height:100%;margin:0}
@media(max-width:34rem){figure{height:36rem}}
figure.screen{position:fixed;inset:0;width:100%;height:100%;z-index:1}</style>
<button id="hostButton">Explore</button><button inert>Unavailable</button>
<figure><div class="regen-showcase" data-regen-showcase id="chain"
 data-rgx-address="host" data-rgx-return="Back to the chain">
<span hidden><button data-rgx-entry hidden>Explore</button></span>''' + scene + '''</div></figure>
<script>
if(location.search==='?component')chain.removeAttribute('data-rgx-address');
if(location.search==='?mixed'){
  const figure=chain.parentElement.cloneNode(true),root=figure.firstElementChild;
  root.id='defaultChain';root.removeAttribute('data-rgx-address');document.body.append(figure);
}
</script>
<script src="manual/guide/assets/regen-explorer.js"></script>
<script>
hostButton.onclick=()=>chain.rgxExplorer.open();
if(chain.dataset.rgxAddress==='host'){
  if(location.search==='?history')chain.addEventListener('rgx-change',e=>history.replaceState(null,'','#part='+encodeURIComponent(e.detail.part)));
  function route(){if(location.hash.startsWith('#part='))chain.rgxExplorer.open(decodeURIComponent(location.hash.slice(6)))}
  window.addEventListener('hashchange',route);route();
}
</script></html>''', encoding='utf-8')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binaries', type=Path, help='directory containing regen and examples/')
    parser.add_argument('output', type=Path, help='new output directory')
    args = parser.parse_args()
    print(json.dumps(build(args.binaries.resolve(), args.output.resolve())))
