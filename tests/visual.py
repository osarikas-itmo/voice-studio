"""Generate temporary standalone Firefox fixtures from real integration-test rows."""
import argparse
import base64
import json
import os
import re
import sqlite3
import subprocess
import wave
from array import array
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def fixture(source, target, page):
    db = sqlite3.connect(source / "studio.sqlite3")
    db.row_factory = sqlite3.Row

    def rows(query, fields=()):
        result = [dict(row) for row in db.execute(query)]
        for row in result:
            for field in fields:
                row[field] = json.loads(row[field])
        return result

    voices = rows("select * from voices")
    refs = rows("select * from refs", ("info",))
    for voice in voices:
        voice["references"] = [ref for ref in refs if ref["voice_id"] == voice["id"]]
    jobs = rows("select id,kind,title,status,stage,completed,total,created,started,ended,error,mix is not null as has_mix from jobs order by created desc")
    results = rows("select r.*, j.kind, j.title from results r join jobs j on r.job_id=j.id order by r.created desc", ("config", "info"))
    by_job = {}
    files = {}
    waveforms = {}
    cover = next((result for result in results if result["kind"] == "cover" and result["config"]["mode"] == "song"), None)
    for result in results:
        by_job.setdefault(result["job_id"], []).append(result)
        if page == "cover" and result != cover:
            continue
        wav = source / "audio" / (result["id"] + ".wav")
        files[f'/api/results/{result["id"]}/audio/wav'] = base64.b64encode(wav.read_bytes()).decode()
        with wave.open(str(wav), "rb") as track:
            samples = array("h", track.readframes(track.getnframes()))
        bins = min(len(samples), 800)
        waveforms[result["id"]] = [max(abs(sample) for sample in samples[i*len(samples)//bins:(i+1)*len(samples)//bins])/32768
                                   for i in range(bins)]
    tables = {row["name"] for row in rows("select name from sqlite_master where type='table'")}
    rvc_models = rows("select * from rvc_models order by created",("meta",)) if "rvc_models" in tables else []
    for model in rvc_models:
        model["compatible"] = "error" not in model["meta"]
        model["has_index"] = bool(model["index_path"])
    rvc_sources = rows("select * from conversion_inputs order by created desc",("info",)) if "conversion_inputs" in tables else []
    python = Path.home() / "local-tts/.qwen/bin/python"
    catalog = json.loads(subprocess.check_output([python, "-m", "studio.catalog"], cwd=ROOT))
    responses = dict(models=catalog, voices=voices, presets=[], projects=rows("select * from projects", ("lines", "settings")),
                     results=results,jobs=jobs,
                     estimate={"seconds": 8.3, "samples": 1})
    responses["rvc/models"] = dict(available=True,models=rvc_models,methods=["rmvpe","pm","harvest","crepe"],threads=22)
    responses["rvc/inputs"] = rvc_sources
    script = (ROOT / "web/app.js").read_text()
    script = re.sub(r"^import .*;\n", "", script, flags=re.MULTILINE)
    script = re.sub(r"^boot\(\);$", "", script, flags=re.MULTILINE)
    lib = (ROOT / "web/icons.js").read_text() + "\n" + re.sub(r"^import .*;\n", "", (ROOT / "web/player.js").read_text(), flags=re.MULTILINE)
    lib += "\n" + (ROOT / "web/rvc.js").read_text()
    initial = json.dumps([responses, by_job, files, waveforms, page], ensure_ascii=False).replace("</", "<\\/")
    prelude = """
let windowErrors=[];
window.addEventListener('error', (event) => windowErrors.push(event.message));
const [responses, byJob, audioFiles, waveforms, fixturePage] = FIXTURE;
const originalFetch = window.fetch.bind(window);
window.fetch = async (input, config) => {
  const path = String(input);
  if (!path.startsWith('/api/')) return originalFetch(input,config);
  if (audioFiles[path]) return originalFetch('data:audio/wav;base64,'+audioFiles[path]);
  const url = new URL(path,'http://127.0.0.1:8765');
  const key = url.pathname.slice(5);
  if (key==='results' && url.searchParams.has('job')) return Response.json(byJob[url.searchParams.get('job')] || []);
  if (key.startsWith('projects/') && key.endsWith('/jobs')) return Response.json(responses.jobs.filter((job)=>job.kind==='script'));
  return Response.json(responses[key] ?? [],{status:200});
};
window.EventSource = class { addEventListener() {} close() {} };
history.replaceState(null,'','#'+(fixturePage==='rvc-lab'?'lab':fixturePage));
""".replace("FIXTURE", initial)
    interaction = """
dock();
S.models=responses.models;S.voices=responses.voices;S.projects=responses.projects;S.jobs=responses.jobs;S.results=responses.results;
S.results.forEach((result)=>resultsById.set(result.id,result));
S.rvc.registry=responses['rvc/models'];S.rvc.inputs=responses['rvc/inputs'];
if(S.rvc.inputs[0]) S.rvc.v2v.source={kind:'upload',id:S.rvc.inputs[0].id};
S.online=true;prepare(S.tts);prepare(S.lab);
if(fixturePage==='rvc-lab'){
  S.labRvc=true;S.rvc.lab.source={kind:'result',id:responses.results.find(r=>r.kind==='tts')?.id,track:'original'};
}
if(fixturePage==='tts' && responses.results.some((item)=>item.kind==='tts' && item.config.rvc)){
  const paired=responses.results.find((item)=>item.kind==='tts' && item.config.rvc);
  S.tts.rvc=asRvcConfig(paired.config.rvc);S.rvc.folded.tts=true;
}
S.labJob=responses.jobs.find((job)=>job.kind===(S.labRvc?'rvc_experiment':'experiment'))?.id || '';
S.labResults=byJob[S.labJob] || [];
render();
if (fixturePage==='tts' && responses.results.some((r)=>r.kind==='tts')) {
  const result=responses.results.find((r)=>r.kind==='tts'&&r.config.rvc)||responses.results.find((r)=>r.kind==='tts');
  $('#editor').value=result.config.text;
  $('#editor').dispatchEvent(new Event('input',{bubbles:true}));
  $('#workspace [data-action=clone-mode][data-id=ICL]').click();
  if (!$('[data-config=transcript]')) throw Error('ICL inspector did not open');
  $('#workspace [data-action=clone-mode][data-id=x-vector]').click();
  const data='data:audio/wav;base64,'+audioFiles[resultAsset(result).url];
  player.asset={...resultAsset(result),url:data};
  player.peaks=waveforms[result.id];
  player.audio.src=data;
  player.mount();
}
if(fixturePage==='v2v' && responses.results.some((r)=>r.kind==='rvc')){
  const result=responses.results.find((r)=>r.kind==='rvc');
  const data='data:audio/wav;base64,'+audioFiles[resultAsset(result).url];
  player.asset={...resultAsset(result),url:data};player.peaks=waveforms[result.id];player.audio.src=data;player.mount();
  if (!document.querySelector('[data-rvc-param=index_rate]').disabled) throw Error('Index Rate must be disabled');
  $('[data-action=result-menu]').click();
  if (!document.querySelector('#dialog a[href*="/original/"]')) throw Error('Original download missing');
  $('#dialog').close();
}
if(fixturePage==='cover') {
  const result=responses.results.find((item)=>item.kind==='cover'&&item.config.mode==='song');
  if (!result) throw Error('A real song cover is required');
  S.cover.model={available:true};
  $('[data-action=cover-mode][data-id=stems]').click();
  if (document.querySelectorAll('[data-cover-upload]').length!==2) throw Error('Both stem inputs must be available');
  $('[data-action=cover-reuse]').click();
  S.cover.result=result.id;
  S.cover.mode='song';
  S.cover.song=result.config.source.id;
  render();
  if ($('[data-action=cover-run]').disabled) throw Error('Song with a model should be ready');
  if (document.querySelectorAll('.cover-tracks tbody tr').length!==5) throw Error('Expected all five cover tracks');
  if (!document.querySelector('a[href$="/instrumental/mp3?download=1"]')) throw Error('Instrumental export missing');
  const asset={...resultAsset(result),title:'Готовый кавер · '+result.config.text};
  const data='data:audio/wav;base64,'+audioFiles[asset.url];
  player.asset={...asset,url:data};player.peaks=waveforms[result.id];player.audio.src=data;player.mount();
}
if ((fixturePage==='lab'||fixturePage==='rvc-lab') && S.labResults.length) {
  $('[data-action=assign-A]')?.click();
  [...document.querySelectorAll('[data-action=assign-B]')][1]?.click();
  if ($('[data-action=compare-A]').disabled) throw Error('A/B slot A unavailable');
}
if (fixturePage==='scripts' && responses.projects.length) {
  S.script={...blankProject(),...responses.projects[0],...responses.projects[0].settings};
  S.rvc.folded.script=true;
  if (!S.script.lines.length) {
    const source=responses.results.filter((r)=>r.kind==='script');
    S.script.lines=source.map((r)=>({...r.config,id:r.config.line_id,pause_ms:r.config.pause_ms,result_id:r.id}));
  }
  S.projectJobs=responses.jobs.filter((job)=>job.kind==='script');
  render();
}
if (windowErrors.length) throw Error(windowErrors.join(', '));
document.documentElement.dataset.visualTest='pass';
"""
    html = (ROOT / "web/index.html").read_text()
    icon = base64.b64encode((ROOT / "web/studio.svg").read_bytes()).decode()
    html = html.replace("/studio.svg", "data:image/svg+xml;base64," + icon)
    html = html.replace('<link rel="stylesheet" href="/style.css">', '<style>' + (ROOT / "web/style.css").read_text() + '</style>')
    html = html.replace('<script type="module" src="/app.js"></script>', "")
    target.write_text(html.replace("</body>", '<script type="module">\n' + lib + '\n' + prelude + script + interaction + '\n</script>\n</body>'))


if __name__ == "__main__":
    os.umask(0o077)
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("target", type=Path)
    parser.add_argument("page", choices=["tts", "voices", "lab", "scripts", "history", "models", "v2v", "rvc-lab", "cover"])
    arguments = parser.parse_args()
    fixture(arguments.data, arguments.target, arguments.page)
