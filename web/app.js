import { icon } from './icons.js';
import { Player, clock } from './player.js';
import { rvcDefaults, asRvcConfig, rvcUi } from './rvc.js';

const $ = (selector, root = document) => root.querySelector(selector);
const esc = (value) => String(value ?? '').replace(/[&<>"']/g, (char) => ({ '&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;' }[char]));
const attr = esc;
const mon = (value, digits = 2) => value == null ? '—' : Number(value).toFixed(digits);
const time = (value) => value ? new Date(value * 1000).toLocaleString('ru-RU', { day:'2-digit', month:'2-digit', hour:'2-digit', minute:'2-digit' }) : '—';
const disabled = (value) => value ? 'disabled' : '';
const button = (glyph, title, action, arg = '', off = false) => `<button type="button" class="icon-button ghost" aria-label="${attr(title)}" title="${attr(title)}" data-action="${action}" data-id="${attr(arg)}" ${disabled(off)}>${icon(glyph)}</button>`;
const textButton = (glyph, text, action, arg = '', type = '', off = false) => `<button type="button" class="${type}" data-action="${action}" data-id="${attr(arg)}" ${disabled(off)}>${glyph ? icon(glyph) : ''}${esc(text)}</button>`;
const option = (value, label, active) => `<option value="${attr(value)}" ${String(active) === String(value) ? 'selected' : ''}>${esc(label)}</option>`;
const empty = (glyph, head, sub = '') => `<div class="empty">${icon(glyph,22)}<b>${esc(head)}</b>${sub ? `<span>${esc(sub)}</span>` : ''}</div>`;
const input = (label, content, help = '') => `<label class="block"${help ? ` title="${attr(help)}"` : ''}><span class="field-title">${esc(label)}</span>${content}</label>`;
const Rvc = rvcUi({esc,icon,input,option,button,textButton,empty,mon,disabled});
const Nav = [
  ['Работа', [['tts','mic','Озвучка'],['design','mic','Дизайн голоса'],['v2v','activity','Преобразование голоса'],['cover','layers','AI-каверы'],['voices','users','Голоса'],['lab','flask','Эксперименты'],['scripts','files','Сценарии']]],
  ['Студия', [['history','history','История'],['models','cpu','Модели']]],
];
const Pages = Object.fromEntries(Nav.flatMap(([,items]) => items.map(([id,glyph,label]) => [id,{glyph,label}])));
const Titles = {
  v2v: ['Преобразование голоса','Voice to Voice'],
  cover: ['AI-каверы','Разделение песни, голос RVC и сведение'],
  design: ['Дизайн голоса','Создание голоса по текстовому описанию'],
  tts: ['Озвучка текста','Text to Speech'], voices: ['Библиотека голосов','Профили и аудиореференсы'],
  lab: ['Лаборатория экспериментов','Параметры, дубль и сравнение'], scripts: ['Редактор сценариев','Реплики и итоговая дорожка'],
  history: ['История генераций','Дубли всех моделей'], models: ['Менеджер моделей','Локальные адаптеры и дополнительные модели'],
};
const labels = {
  threads:'CPU-потоки', seed:'Seed', temperature:'Temperature', top_p:'Top P', top_k:'Top K',
  repetition_penalty:'Repetition penalty', max_new_tokens:'Лимит токенов', do_sample:'Сэмплирование',
  subtalker_dosample:'Сэмплирование Subtalker', subtalker_temperature:'Subtalker temperature',
  subtalker_top_k:'Subtalker Top K', subtalker_top_p:'Subtalker Top P', speed:'Скорость',
  length_penalty:'Length penalty', min_p:'Min P', cfg_weight:'CFG weight', exaggeration:'Exaggeration',
};
const stages = { loading:'Загрузка модели', converting:'Конвертация референса', conditioning:'Подготовка голоса',
  generating:'Синтез', scoring:'Оценка сходства', mixing:'Склейка дорожки', rvc_loading:'Загрузка RVC', rvc_converting:'Преобразование RVC',
  cover_preparing:'Подготовка дорожек', cover_separating:'Разделение · Hybrid Demucs', cover_mixing:'Сведение кавера' };
const statuses = { queued:'В очереди', running:'Выполняется', done:'Готово', failed:'Ошибка', cancelled:'Отменено' };
const languages = {ru:'Русский',Russian:'Русский',Auto:'Авто',en:'Английский',English:'Английский',Chinese:'Китайский',zh:'Китайский',
  Japanese:'Японский',ja:'Японский',Korean:'Корейский',ko:'Корейский',German:'Немецкий',de:'Немецкий',
  French:'Французский',fr:'Французский',Spanish:'Испанский',es:'Испанский',Portuguese:'Португальский',pt:'Португальский',Italian:'Итальянский',it:'Итальянский'};
const candidate = [
  ['GPT-SoVITS','TTS / обучение','MIT · русский вне официального списка','https://github.com/RVC-Boss/GPT-SoVITS'],
  ['CosyVoice','TTS / обучение','Apache-2.0 · CosyVoice 3 поддерживает русский','https://github.com/FunAudioLLM/CosyVoice'],
  ['F5-TTS Russian','TTS','CC BY-NC 4.0 · русские веса сообщества','https://huggingface.co/Misha24-10/F5-TTS_RUSSIAN'],
  ['Ultimate Vocal Remover','Разделение дорожек','MIT для приложения · условия весов зависят от модели','https://github.com/Anjok07/ultimatevocalremovergui'],
];
const defaultsRange = () => ({parameter:'temperature',start:0.2,end:0.8,step:0.1});
const blankProject = () => ({ title: 'Новый сценарий', lines: [], selected: 0, fps: 30, normalize: true });
const S = {
  page: location.hash.slice(1) || 'tts', models:[], voices:[], presets:[], projects:[], jobs:[], projectJobs:[], results:[], labResults:[],
  tts: { text:'', takes:1, params:{} }, lab: { text:'', takes:1, params:{}, similarity:true },
  ranges:[defaultsRange()], bench:false, labJob:'', labRank:'order', compare:{}, favorite:false, search:'', resultLimit:100,
  labRvc:false, lastTtsLab:'', lastRvcLab:'',
  rvc:{ registry:{models:[], methods:[],available:false},inputs:[],folded:{tts:false,script:false},
    v2v:{tab:'upload',source:null,config:null},lab:{tab:'result',source:null,config:null,model_ids:[],f0_methods:[],ranges:[{parameter:'f0up_key',start:0,end:4,step:2}]},
    modal:{config:null},cover:{config:null} },
  cover:{mode:'song',song:'',vocals:'',instrumental:'',model:{available:false},result:'',job:'',busy:false,
    mix:{vocal_db:0,instrumental_db:0}},
  design:{description:'',text:'',language:'Russian',takes:1,params:{temperature:.5,top_p:.9,top_k:50,repetition_penalty:1.05,threads:4,seed:null},job:''},
  voice:'', script:blankProject(), dock:'player', etat:null, worker:'', online:false, advanced:false,
};
if (!Pages[S.page]) S.page = 'tts';
try { Object.assign(S.tts, JSON.parse(localStorage.getItem('voice-tts-draft') || '{}')); } catch { /* start with defaults */ }

function toast(message, error = false) {
  const box = document.createElement('div');
  box.className = 'toast' + (error ? ' error' : '');
  box.innerHTML = `${icon(error?'info':'check')}<span>${esc(message)}</span>${button('x','Закрыть','close-toast')}`;
  $('#toasts').append(box);
  setTimeout(() => box.remove(), error ? 8500 : 4300);
}

async function api(path, method = 'GET', body) {
  const options = { method };
  if (body !== undefined) {
    options.headers = { 'Content-Type': body instanceof Blob ? 'application/octet-stream' : 'application/json' };
    options.body = body instanceof Blob ? body : JSON.stringify(body);
  }
  const response = await fetch('/api' + path, options);
  const payload = await response.json();
  if (!response.ok) throw new Error(payload.detail || 'Ошибка студии');
  return payload;
}

const M = (id) => S.models.find((m) => m.id === id);
const V = (id) => S.voices.find((v) => v.id === id);
const resultAsset = (r, track='output') => track==='original' && r.info.original ?
  ({url: '/api/results/'+r.id+'/original/wav',title:'Исходник · '+r.config.text,duration:r.info.original.duration,id:r.id+'-original'}) : ({ url: `/api/results/${r.id}/audio/wav`, title:r.config.text, duration:r.info.duration, id:r.id });
const referenceAsset = (r, clip = false) => ({ url: `/api/references/${r.id}/audio${clip ? '?clip=1&v='+r.start+'-'+r.end : ''}`, title:r.name, duration:clip ? r.end-r.start : r.info.duration, id:r.id });
const mixAsset = (j) => ({ url: `/api/jobs/${j.id}/audio/wav`, title:j.title, id:j.id });
const resultsById = new Map();
function firstRvc() {
  return S.rvc.registry.models.find((m)=>m.compatible)?.id || '';
}
function rvcConfig(scope) {
  const fallback=firstRvc();
  if (scope==='v2v' || scope==='lab' || scope==='modal' || scope==='cover') {
    const target=S.rvc[scope];
    if (!target.config) target.config=asRvcConfig(null,fallback);
    if (!target.config.model_id) target.config.model_id=fallback;
    return target.config;
  }
  const owner=scope==='script'?S.script:scope==='line'?current():S.tts;
  if (!owner) return rvcDefaults(fallback);
  if (!owner.rvc || !('enabled' in owner.rvc)) owner.rvc=asRvcConfig(owner.rvc,fallback);
  if (!owner.rvc.model_id) owner.rvc.model_id=fallback;
  return owner.rvc;
}
function rvcPayload(config, force=false) {
  return { enabled:force || config.enabled, model_id:config.model_id, params:{...config.params} };
}
function rvcLineMode(line) {
  return line.rvc_mode || (line.rvc?.enabled ? 'override' : 'inherit');
}
function scriptRvcInspector(line) {
  const registry=S.rvc.registry;
  const mode=rvcLineMode(line);
  return Rvc.panel('script',rvcConfig('script'),registry,S.rvc.folded.script,true,'RVC для сценария') +
    `<div class="ins-section">
      <div class="section-label">RVC для реплики</div>
      ${input('Режим',`<select id="rvc-line-mode">${option('inherit','Как в сценарии',mode)}${option('off','Выключено',mode)}${option('override','Свой голос RVC',mode)}</select>`)}
      ${mode==='override'?Rvc.controls('line',rvcConfig('line'),registry,false):''}
    </div>`;
}
function sourcePicker(scope) {
  return Rvc.sources(scope,S.rvc[scope],S.rvc.inputs,S.voices,S.results);
}
function rvcSourceAsset(scope) {
  const source=S.rvc[scope].source;
  if (source?.kind==='reference') {
    const ref=refById(source.id);
    return ref?referenceAsset(ref,true):null;
  }
  if (source?.kind==='result') {
    const result=resultsById.get(source.id);
    return result?resultAsset(result,source.track):null;
  }
  if (source?.kind==='upload') {
    const input=S.rvc.inputs.find((item)=>item.id===source.id);
    return input?{url:'/api/rvc/inputs/'+input.id+'/audio',title:input.name,duration:input.info.duration,id:input.id}:null;
  }
  return null;
}
async function loadRvc() {
  const [registry,inputs]=await Promise.all([
    api('/rvc/models').catch((error)=>({available:false,models:[],methods:[],error:error.message})),
    api('/rvc/inputs').catch(()=>[]),
  ]);

  const active=S.rvc.registry.loaded;
  S.rvc.registry=registry;
  S.rvc.registry.loaded=active ?? registry.models.find((m)=>m.loaded)?.id ?? null;
  S.rvc.inputs=inputs;
  if (!S.rvc.v2v.source && inputs.length) S.rvc.v2v.source={kind:'upload',id:inputs[0].id};
}
async function uploadRvcAudio(scope,file) {
  if (!file) return;
  const item=await api('/rvc/inputs?name='+encodeURIComponent(file.name),'POST',file);
  S.rvc.inputs=[item,...S.rvc.inputs];
  Object.assign(S.rvc[scope],{tab:'upload',source:{kind:'upload',id:item.id}});
  render();
  toast('Исходная дорожка добавлена');
}
function rvcDownloadLinks(result, original=false) {
  const route=original?'original':'audio';
  return ['wav','mp3'].map((format)=>`<a class="button" href="/api/results/${result.id}/${route}/${format}?download=1" download>${format.toUpperCase()}</a>`).join('');
}
function rvcRows() {
  const rows=S.results.filter((r)=>r.kind==='rvc').slice(0,12);
  return resultTable(rows,'rvc');
}
function v2vPage() {
  const cfg=rvcConfig('v2v');
  return `<div class="workgrid"><div class="left-pane">${head('v2v',textButton('history','История','go-history'))}
    <div class="workspace-inner">${sourcePicker('v2v')}
    <div class="toolbar run-actions"><span class="spacer"></span>${textButton('activity','Преобразовать','rvc-run','','primary',
      !S.rvc.v2v.source || !cfg.model_id || !S.rvc.registry.available)}</div>
    <div class="row"><h2 class="section-title">${icon('audio')} Преобразованные дорожки</h2><span class="spacer"></span><small class="mono">WAV / MP3</small></div>
    <div id="result-area">${rvcRows()}</div></div></div>
    <aside class="inspector"><div class="inspector-head"><h2>${icon('sliders')} Параметры RVC</h2></div>
      <div class="ins-section">${Rvc.controls('v2v',cfg,S.rvc.registry,false)}</div>
      <div class="ins-section"><div class="section-label">Пресеты RVC</div><div class="actions">
        <select id="rvc-preset" aria-label="Пресет RVC" style="flex:1">${option('','Выберите пресет','')}${S.presets.filter((p)=>p.config.model==='rvc').map((p)=>option(p.id,p.name,'')).join('')}</select>
        ${button('bookmark','Сохранить настройки RVC','rvc-preset')}${button('trash','Удалить пресет RVC','rvc-delete-preset')}</div></div>
    </aside></div>`;
}

function voiceDesignPage() {
  const d=S.design, model=M('qwen-voice-design');
  const examples=[['Уставший мужчина','Мужчина около 45 лет, низкий баритон, спокойная сухая речь, слегка хриплый тембр, усталый ироничный характер, медленный темп.'],['Энергичная женщина','Молодая энергичная женщина, звонкий тёплый тембр, выразительная интонация, любопытство и искренняя радость, быстрый темп.'],['Холодный ИИ','Невозмутимый искусственный интеллект, чистый нейтральный голос без дыхания, ровная интонация, точная дикция, умеренный темп.'],['Тревожный мужчина','Загадочный мужчина, тихий низкий голос, близкая запись, тревожные паузы, осторожная интонация, медленный темп.']];
  return `<div class="workgrid"><div class="left-pane">${head('design')}
    <div class="workspace-inner"><div class="ins-section"><div class="section-label">Описание голоса</div>
      <textarea rows="5" data-vd="description" placeholder="Опишите возраст, тембр, эмоцию, темп и манеру речи…">${esc(d.description)}</textarea>
      <div class="actions vd-examples">${examples.map(([name,value])=>`<button type="button" class="ghost" data-action="vd-example" data-id="${attr(value)}">${esc(name)}</button>`).join('')}</div></div>
    <div class="ins-section"><div class="section-label">Тестовая реплика</div><textarea rows="3" data-vd="text" placeholder="Введите реплику персонажа…">${esc(d.text)}</textarea></div>
    <div class="toolbar run-actions"><span class="spacer"></span>${textButton('mic','Создать варианты','voice-design-run','','primary',!d.description.trim()||!d.text.trim())}</div>
    <div id="design-progress">${voiceDesignProgress()}</div>
    <div class="row"><h2 class="section-title">${icon('audio')} Результаты</h2><span class="spacer"></span><small class="mono">VoiceDesign → профиль Base</small></div>
    <div id="result-area">${voiceDesignResults()}</div></div></div>
    <aside class="inspector"><div class="inspector-head"><h2>${icon('sliders')} Параметры VoiceDesign</h2></div><div class="ins-section">
      ${input('Модель',`<select disabled>${option('qwen-voice-design',model?.name||'Qwen3-TTS VoiceDesign','qwen-voice-design')}</select>`)}
      ${input('Язык',`<select data-vd="language">${(model?.languages||['Russian','English']).map((x)=>option(x,languages[x]||x,d.language)).join('')}</select>`)}
      ${input('Дубли',`<input type="number" min="1" max="12" data-vd="takes" value="${d.takes}">`)}
      ${Object.entries(model?.parameters||{}).filter(([k])=>!['threads','seed'].includes(k)).map(([k,s])=>input(labels[k]||k,`<input type="number" min="${s.min}" max="${s.max}" step="${s.step}" data-vd="${k}" value="${d.params[k]??s.default}">`)).join('')}
      ${input('CPU-потоки',`<input type="number" min="1" max="${model?.parameters?.threads?.max||22}" data-vd="threads" value="${d.params.threads}">`)}
      ${input('Seed',`<input type="number" min="0" max="4294967295" data-vd="seed" placeholder="авто" value="${d.params.seed??''}">`)}
      ${model?.available?'':'<p class="note error">Веса VoiceDesign не установлены. Кнопка доступна для проверки, а запуск сообщит точную причину.</p>'}
      <p class="note">VoiceDesign создаёт тестовый голос. Для постоянного персонажа сохраните удачный вариант как профиль и используйте его через Base TTS.</p></div></aside></div>`;
}
function voiceDesignResults() {
  const rows=S.results.filter((r)=>r.kind==='voice_design').slice(0,12);
  if(!rows.length)return empty('mic','Вариантов пока нет','Введите описание и тестовую реплику.');
  return `<div class="table-box"><table><thead><tr><th>Аудио</th><th>Описание</th><th>Время / RTF</th><th>Экспорт</th><th></th></tr></thead><tbody>${rows.map((r)=>`<tr><td>${button('play','Прослушать','play-result',r.id)}</td><td><div class="ellipsis" title="${attr(r.config.description)}">${esc(r.config.description)}</div><small>${esc(r.config.text)}</small></td><td class="mono">${mon(r.info.elapsed,1)} с · ${mon(r.info.rtf)}</td><td><div class="actions"><a class="button" href="/api/results/${r.id}/audio/wav?download=1" download>WAV</a><a class="button" href="/api/results/${r.id}/audio/mp3?download=1" download>MP3</a></div></td><td>${textButton('users','Сохранить голос','vd-save',r.id)}</td></tr>`).join('')}</tbody></table></div>`;
}
function voiceDesignProgress() {
  const job=S.jobs.find((item)=>item.id===S.design.job);
  if(!job || job.status==='done')return '';
  const status=job.status==='running'?stages[job.stage] || 'Подготовка':statuses[job.status];
  return `<div class="row cover-progress"><span class="status-${job.status}">${esc(status)}</span><small class="ellipsis" title="${attr(job.error || job.title)}">${esc(job.error || job.title)}</small><span class="spacer"></span><progress value="${job.completed}" max="${job.total}" aria-label="Варианты VoiceDesign"></progress><span class="mono">${job.completed}/${job.total}</span>${['queued','running'].includes(job.status)?button('x','Отменить генерацию','cancel-job',job.id):''}</div>`;
}
async function runVoiceDesign(){const d=S.design;if(!M('qwen-voice-design')?.available)throw new Error('Веса VoiceDesign не установлены. Установите Qwen3-TTS-12Hz-1.7B-VoiceDesign в локальный HF-кэш.'); const params={...d.params}; params.seed=params.seed===''?null:params.seed; const response=await api('/voice-design','POST',{description:d.description,text:d.text,language:d.language,takes:d.takes,params});d.job=response.id;render();toast('Варианты голоса добавлены в очередь');}
function saveVoiceDesign(id){const result=resultsById.get(id);if(!result)return; modal('Сохранить голосовой профиль',`${input('Название','<input required name="name" maxlength="100" placeholder="Например, Нора">')}${input('Транскрипция референса',`<textarea required name="transcript" rows="3">${esc(result.config.text)}</textarea>`)}`,async(form)=>{await api('/results/'+id+'/voice-profile','POST',{name:form.get('name'),transcript:form.get('transcript')});await loadLists();toast('Голосовой профиль сохранён');},'Сохранить');}

const coverTracks = {song:'Оригинальная песня',mix:'Готовый кавер',vocals:'Исходный вокал',converted:'Вокал RVC',instrumental:'Инструментал'};
function coverPicker(track, label) {
  const picked=S.cover[track];
  return `<div class="cover-picker">
    <label class="dropzone rvc-dropzone cover-drop" data-cover-drop="${track}">${icon('upload')}
      <span><b>${label}</b><small>Перетащите файл или выберите</small></span>
      <input type="file" aria-label="Загрузить ${label.toLocaleLowerCase('ru')}" data-cover-upload="${track}" accept="audio/*,video/*,.ogg,.opus,.m4a,.flac,.webm,.aac,.aiff"></label>
    <div class="row rvc-input-row"><select aria-label="${label} из загрузок" data-cover-source="${track}">
      ${option('','Выберите из загруженных',picked)}${S.rvc.inputs.map((item)=>option(item.id,item.name,picked)).join('')}</select>
      ${button('play','Прослушать исходник','cover-play-input',track,!picked)}</div>
  </div>`;
}
function coverProgress() {
  const job=S.jobs.find((item)=>item.id===S.cover.job) || S.jobs.find((item)=>item.kind==='cover');
  if(!job || job.status==='done')return '';
  const status=job.status==='running'?stages[job.stage] || 'Подготовка':statuses[job.status];
  return `<div class="row cover-progress"><span class="status-${job.status}">${esc(status)}</span>
    <small class="ellipsis" title="${attr(job.error || job.title)}">${esc(job.error || job.title)}</small><span class="spacer"></span>
    ${['queued','running'].includes(job.status)?`<progress value="${job.completed}" max="${job.total}" aria-label="Этапы кавера"></progress>
      <span class="mono">${job.completed}/${job.total}</span>${button('x','Отменить кавер','cancel-job',job.id)}`:''}</div>`;
}
function coverTrackList(result) {
  const root=`/api/results/${result.id}/cover/`;
  const tracks=result.info.original?Object.keys(coverTracks):Object.keys(coverTracks).filter((key)=>key!=='song');
  return `<div class="table-box"><table class="cover-tracks"><thead><tr><th>Дорожка</th><th>Длина</th><th>Экспорт</th></tr></thead><tbody>
    ${tracks.map((key)=>{
      const meta=key==='song'?result.info.original:key==='mix'?result.info:result.info.cover[key];
      const playing=player?.asset?.id===`${result.id}-cover-${key}` || (key==='mix' && player?.asset?.id===result.id);
      return `<tr class="${playing?'current':''}"><td><div class="actions">
      ${button('play',`Прослушать · ${coverTracks[key]}`,'cover-play-track',`${result.id}:${key}`)}
      <span>${coverTracks[key]}</span></div></td><td class="mono">${clock(meta.duration,true)}</td><td><div class="actions">
      ${['wav','mp3'].map((format)=>`<a class="button" href="${root}${key}/${format}?download=1" download>${format.toUpperCase()}</a>`).join('')}</div></td></tr>`;
    }).join('')}</tbody></table></div>`;
}
function coverResults() {
  const rows=S.results.filter((r)=>r.kind==='cover');
  const selected=resultsById.get(S.cover.result) || rows[0];
  if(!selected)return `<div class="table-box">${empty('layers','Каверов пока нет')}</div>`;
  const all=rows.some((item)=>item.id===selected.id)?rows:[selected,...rows];
  const {config,info}=selected;
  const pitch=config.rvc.params.f0up_key;
  return `<div class="row cover-result-row"><select id="cover-result" aria-label="Готовый кавер">
    ${all.map((r)=>option(r.id,`${time(r.created)} · ${r.config.text}`,selected.id)).join('')}</select>
    <button type="button" class="icon-button ghost ${selected.favorite?'active':''}" data-action="favorite" data-id="${selected.id}" aria-pressed="${selected.favorite}" aria-label="Избранное" title="Избранное">${icon('star')}</button>
    ${button('repeat','Использовать настройки кавера','cover-reuse',selected.id)}
    </div><p class="note cover-result-info"><b>${esc(config.rvc.name)}</b> <span class="mono">${pitch>0?'+':''}${pitch} пт · ${mon(info.elapsed,1)} с · RTF ${mon(info.rtf)}</span>
    ${info.cover.separation_cached?'<span>Разделение из кэша</span>':''}</p>${coverTrackList(selected)}`;
}
function coverPage() {
  const c=S.cover;
  const options=rvcConfig('cover');
  const songMode=c.mode==='song';
  const cached=S.results.some((item)=>item.kind==='cover'&&item.config.mode==='song'&&item.config.source.id===c.song);
  const ready=S.rvc.registry.available && S.rvc.registry.models.some((model)=>model.compatible&&model.id===options.model_id)
    && (songMode?c.song && (c.model.available || cached):c.vocals && c.instrumental && c.vocals!==c.instrumental);
  const gain=(key,label)=>`<label class="paramrow two"><span class="field-title">${label}</span>
    <input type="number" min="-30" max="12" step="0.5" aria-label="${label}" data-cover-gain="${key}" value="${c.mix[key]}"></label>`;
  return `<div class="workgrid"><div class="left-pane">${head('cover')}
    <div class="workspace-inner"><div class="row"><h2 class="section-title">${icon('audio')} Исходные дорожки</h2><span class="spacer"></span>
    <div class="segmented">${[['song','Песня'],['stems','Готовые дорожки']].map(([key,title])=>`<button type="button" data-action="cover-mode" data-id="${key}" aria-pressed="${c.mode===key}">${title}</button>`).join('')}</div></div>
    <div class="cover-sources">${songMode?coverPicker('song','Песня'):coverPicker('vocals','Вокал')+coverPicker('instrumental','Инструментал')}</div>
    ${songMode&&!c.model.available&&!cached?`<div class="row cover-install"><small>Для разделения установите веса<br><code>./install-cover</code></small><span class="spacer"></span>${textButton('repeat','Проверить','cover-check')}</div>`:''}
    <div class="toolbar run-actions cover-run-actions"><span class="spacer"></span>${textButton('layers','Создать кавер','cover-run','','primary',!ready || c.busy)}</div>
    <div id="cover-progress">${coverProgress()}</div>
    <div class="row"><h2 class="section-title">${icon('layers')} Результат</h2></div>
    <div id="result-area">${coverResults()}</div></div></div>
    <aside class="inspector"><div class="inspector-head"><h2>${icon('sliders')} Параметры кавера</h2></div>
      <div class="ins-section"><div class="section-label">Вокал RVC</div>${Rvc.controls('cover',options,S.rvc.registry,false)}
      <p class="note">Pitch Shift меняет высоту вокала. При смене тональности учитывайте инструментал.</p></div>
      <div class="ins-section"><div class="section-label">Сведение</div>${gain('vocal_db','Вокал, дБ')}${gain('instrumental_db','Инструментал, дБ')}</div>
    </aside></div>`;
}

async function uploadCover(track,file) {
  if(!file || S.cover.busy)return;
  S.cover.busy=true;render();
  try {
    const item=await api('/rvc/inputs?name='+encodeURIComponent(file.name),'POST',file);
    S.rvc.inputs=[item,...S.rvc.inputs];S.cover[track]=item.id;
  } finally { S.cover.busy=false;render(); }
}

async function runCover() {
  if(S.cover.busy || $('[data-action=cover-run]')?.disabled)return;
  const c=S.cover;
  const mixer=[...document.querySelectorAll('[data-cover-gain]')];
  if(mixer.some((node)=>!node.reportValidity()))return;
  const fileIds=c.mode==='song'?{song_id:c.song}:{vocals_id:c.vocals,instrumental_id:c.instrumental};
  c.busy=true;render();
  try {
    const response=await api('/cover','POST',{mode:c.mode,...fileIds,mix:c.mix,rvc:rvcPayload(rvcConfig('cover'),true)});
    c.job=response.id;c.result='';toast('Кавер добавлен в очередь');
  } finally { c.busy=false;render(); }
}
function rvcRangeDefault(parameter='f0up_key') {
  if (parameter==='protect') return {parameter,start:.2,end:.5,step:.15};
  if (parameter==='index_rate') return {parameter,start:0,end:1,step:.5};
  return {parameter,start:0,end:4,step:2};
}
function rvcLabPage() {
  const lab=S.rvc.lab, registry=S.rvc.registry;
  const config=rvcConfig('lab');
  const modelIds=lab.model_ids.length?lab.model_ids:[config.model_id];
  const pitchMethods=lab.f0_methods.length?lab.f0_methods:[config.params.f0method];
  const index=modelIds.every((id)=>registry.models.find((m)=>m.id===id)?.has_index);
  const parameterList=[['f0up_key','Pitch Shift'],['protect','Protect'],...(index?[['index_rate','Index Rate']]:[])];
  return `<div class="workgrid lab-grid"><div class="left-pane">${head('lab',labTabs())}
    <div class="workspace-inner">${sourcePicker('lab')}
    <div class="experiment-settings">
      <div class="row"><h2>Варианты RVC</h2><span class="spacer"></span>
      ${button('plus','Добавить числовой диапазон','rvc-add-range','',lab.ranges.length>=parameterList.length)}</div>
      <div class="rvc-options"><span class="field-title">Модели</span>${registry.models.filter((m)=>m.compatible).map((m)=>
        `<label class="muted"><input type="checkbox" data-rvc-choice="model_ids" value="${attr(m.id)}" ${modelIds.includes(m.id)?'checked':''}> ${esc(m.name)}</label>`).join('')}</div>
      <div class="rvc-options"><span class="field-title">Методы F0</span>${registry.methods.map((m)=>
        `<label class="muted"><input type="checkbox" data-rvc-choice="f0_methods" value="${attr(m)}" ${pitchMethods.includes(m)?'checked':''}> ${esc(Rvc.methods[m])}</label>`).join('')}</div>
      ${lab.ranges.map((range,index)=>`<div class="range-line">
        <label><span class="field-title">Параметр</span><select style="width:100%" data-rvc-range="${index}" data-field="parameter">${parameterList.map(([key,title])=>option(key,title,range.parameter)).join('')}</select></label>
        ${[['start','От'],['end','До'],['step','Шаг']].map(([key,title])=>`<label><span class="field-title">${title}</span><input style="width:100%" aria-label="${title}" type="number" step="any" data-rvc-range="${index}" data-field="${key}" value="${attr(range[key])}"></label>`).join('')}
        ${button('trash','Удалить диапазон','rvc-remove-range',index)}</div>`).join('')}
    </div>
    <div class="toolbar run-actions"><span class="spacer"></span>${textButton('activity','Поставить серию в очередь','rvc-series','','primary',
        !lab.source||!modelIds.length||!registry.available)}</div>
    ${labOutput()}
    </div></div><aside class="inspector"><div class="inspector-head"><h2>${icon('sliders')} Базовые параметры RVC</h2></div>
    <div class="ins-section">${Rvc.controls('lab',config,registry,false)}</div></aside></div>`;
}
function labTabs() {
  return `<div class="segmented">
    <button data-action="lab-mode" data-id="sweep" aria-pressed="${!S.labRvc&&!S.bench}">Серия</button>
    <button data-action="lab-mode" data-id="bench" aria-pressed="${!S.labRvc&&S.bench}">Бенчмарк</button>
    <button data-action="lab-mode" data-id="rvc" aria-pressed="${S.labRvc}">RVC</button></div>`;
}
function labJobs() {
  return S.jobs.filter((job)=>S.labRvc?job.kind==='rvc_experiment':['experiment','benchmark'].includes(job.kind));
}
function labOutput() {
  const jobs=labJobs();
  return `<div class="row"><h2>Сравнение A/B</h2><span class="spacer"></span>
    <select id="lab-job" aria-label="Серия">${option('','Выберите серию',S.labJob)}${jobs.map((j)=>option(j.id,time(j.created)+' · '+j.title.slice(0,26),S.labJob)).join('')}</select>
    <select id="lab-rank" aria-label="Сортировка">${[ ['order','По порядку'],['cosine','По сходству'],['rtf','По RTF'],['rating','По оценке'] ]
      .filter(([key])=>!S.labRvc||key!=='cosine').map(([key,title])=>option(key,title,S.labRank)).join('')}</select></div>
    <div id="result-area">${labResults()}</div>`;
}


function defaults(id) {
  return Object.fromEntries(Object.entries(M(id)?.parameters || {}).map(([key,spec]) => [key,spec.default]));
}
function prepare(config, autoVoice = true) {
  if (!M(config.model)) config.model = S.models.find((m) => m.available)?.id || S.models[0]?.id || '';
  const model = M(config.model);
  if (!model) return config;
  config.params = Object.fromEntries(Object.entries(defaults(config.model)).map(([key,value]) => [key, config.params?.[key] ?? value]));
  if (!model.languages.includes(config.language)) config.language = model.languages.find((language) => ['ru','Russian'].includes(language)) || model.languages[0];
  if (!V(config.voice_id) && autoVoice) config.voice_id = S.voices.find((voice) => voice.references.length)?.id || '';
  const references = V(config.voice_id)?.references || [];
  if (!references.some((ref) => ref.id === config.reference_id) && autoVoice) config.reference_id = references[0]?.id || '';
  return config;
}
function current() {
  if (S.page === 'scripts') return S.script.lines[S.script.selected];
  return S.page === 'lab' ? S.lab : S.tts;
}
function draft() {
  localStorage.setItem('voice-tts-draft',JSON.stringify(S.tts));
}
function head(page, buttons = '', sub = '') {
  return `<div class="page-head"><div><h1>${Titles[page][0]}</h1><p class="overline">${esc(sub || Titles[page][1])}</p></div><div class="actions">${buttons}</div></div>`;
}
function navigate(page) {
  if (!Pages[page]) return;
  if (location.hash !== '#' + page) location.hash = page;
  else if (S.page !== page) { S.page = page; render(); }
}
function chrome() {
  $('#nav').innerHTML = Nav.map(([group,items]) => `<div class="nav-group">${group}</div>` +
    items.map(([id,glyph,label]) => `<a class="nav-button" href="#${id}" title="${label}" ${S.page===id?'aria-current="page"':''}>${icon(glyph)}<span>${label}</span></a>`).join('')).join('');
  $('#shortcuts').innerHTML = icon('keyboard') + '<span>Горячие клавиши</span>';
  $('#breadcrumb').innerHTML = `<span>Студия</span>${icon('chev',13)}<b>${esc(Pages[S.page].label)}</b>`;
  status();
}
function status() {
  const count = S.jobs.filter((j) => ['queued','running'].includes(j.status)).length;
  $('#job-button').innerHTML = `${icon('list')} Очередь <code class="job-count">${count}</code>`;
  $('#connection-label').textContent = S.online ? 'Локально' : 'Связь прервана';
  $('#connection-dot').classList.toggle('ok',S.online);
  const activeRvc=S.rvc.registry.models.find((m)=>m.id===S.rvc.registry.loaded);
  $('#worker-info').textContent = S.worker==='rvc' ? (activeRvc?.name || 'RVC')+' · в памяти' : S.worker ? `${M(S.worker)?.name || S.worker} · в памяти` : 'Модель не загружена';
  const running = S.jobs.find((job) => job.status === 'running');
  $('#status-note').textContent = running ? `${stages[running.stage] || 'Подготовка'} · ${running.completed}/${running.total}` : 'Локальная обработка';
}
function parameter(name,spec,value) {
  const title = labels[name] || name;
  if (typeof spec.default === 'boolean') return `<label class="paramrow check"><span class="field-title">${title}</span><input type="checkbox" data-param="${name}" ${value?'checked':''}></label>`;
  const limits = `min="${spec.min}" max="${spec.max}" step="${spec.step}"`;
  const slider = name !== 'seed' && name !== 'max_new_tokens' && name !== 'threads';
  return `<div class="paramrow ${slider?'':'two'}"><label for="param-${name}" class="field-title" title="${title}">${title}</label>
    ${slider?`<input type="range" ${limits} value="${attr(value)}" data-range="${name}" aria-label="${title}">`:''}
    <input id="param-${name}" type="number" ${limits} data-param="${name}" value="${attr(value)}" placeholder="${name==='seed'?'авто':''}"></div>`;
}
function inspector(config, script = false) {
  const model = M(config?.model);
  if (!config || !model) return `<aside class="inspector"><div class="inspector-head"><h2>${icon('sliders')} Параметры</h2></div>${empty('sliders',script?'Выберите реплику':'Модели недоступны')}</aside>`;
  const refs = V(config.voice_id)?.references || [];
  const ref = refs.find((item) => item.id === config.reference_id);
  const basic = new Set(['temperature','top_p','top_k','threads','seed','exaggeration','cfg_weight','speed']);
  const specs = Object.entries(model.parameters).filter(([key]) => key !== 'mode');
  return `<aside class="inspector">
    <div class="inspector-head"><h2>${icon('sliders')} Параметры ${script?'реплики':''}</h2>${button('repeat','Сбросить параметры модели','reset-params')}</div>
    <div class="ins-section">
      <div class="section-label">Источник</div>
      ${input('Модель',`<select data-config="model">${S.models.map((m)=>option(m.id,m.name+(m.available?'':' · нет весов'),config.model)).join('')}</select>`)}
      ${input('Язык',`<select data-config="language">${model.languages.map((lang)=>option(lang,languages[lang] || lang,config.language)).join('')}</select>`)}
      ${input('Голос',`<select data-config="voice_id">${option('','Выберите голос',config.voice_id)}${S.voices.map((v)=>option(v.id,v.name,config.voice_id)).join('')}</select>`)}
      ${input('Референс',`<select data-config="reference_id" ${disabled(!refs.length)}>${option('','Выберите запись',config.reference_id)}${refs.map((r)=>option(r.id,`${r.name} · ${clock(r.end-r.start)}`,config.reference_id)).join('')}</select>`)}
      ${ref?`<div class="row"><small class="mono">${mon(ref.end-ref.start,2)} с · ${ref.info.sample_rate/1000} кГц</small><span class="spacer"></span>${button('play','Прослушать референс','play-reference',ref.id)}</div>`:S.voices.length?'':`<button type="button" class="inline" data-action="new-voice">${icon('plus',14)} Создать голос</button>`}
    </div>
    ${script?scriptRvcInspector(config):S.page==='tts'?Rvc.panel('tts',rvcConfig('tts'),S.rvc.registry,S.rvc.folded.tts):''}
    ${model.parameters.mode?`<div class="ins-section"><div class="section-label">Клонирование</div><div class="segmented">${model.parameters.mode.choices.map((mode)=>`<button type="button" aria-pressed="${config.params.mode===mode}" data-action="clone-mode" data-id="${mode}">${mode}</button>`).join('')}</div>
      ${config.params.mode==='ICL'?input('Транскрипция референса',`<textarea rows="2" data-config="transcript" placeholder="${attr(ref?.transcript || 'Точный текст выбранного фрагмента') }">${esc(config.transcript ?? '')}</textarea>`):'<p class="note">x-vector использует тембр голоса. Для ICL нужна транскрипция.</p>'}</div>`:''}
    <div class="ins-section"><div class="section-label">Синтез · CPU</div>
      ${specs.filter(([key])=>basic.has(key)).map(([key,spec])=>parameter(key,spec,config.params[key])).join('')}
      <details class="settings" ${S.advanced?'open':''}><summary>Дополнительные параметры</summary>${specs.filter(([key])=>!basic.has(key)).map(([key,spec])=>parameter(key,spec,config.params[key])).join('')}</details>
    </div>
    ${script?'':`<div class="ins-section"><div class="section-label">Пресеты</div>
      <div class="actions"><select aria-label="Выбрать пресет" id="preset-select" style="flex:1">${option('','Выбрать пресет','')}${S.presets.filter((p)=>p.config.model!=='rvc').map((p)=>option(p.id,p.name,'')).join('')}</select>
      ${button('bookmark','Сохранить текущие настройки как пресет','save-preset')}${button('trash','Удалить выбранный пресет','delete-preset')}</div></div>`}
  </aside>`;
}
function editor(config,label) {
  return `<section class="editor-panel" aria-label="${label}"><div class="editor-head"><h2 class="section-title">${icon('files')} ${label}</h2>${button('x','Очистить текст','clear-text','',!config.text)}</div>
  <textarea id="editor" data-config="text" spellcheck="true" maxlength="3600" placeholder="Введите или вставьте текст для озвучки…" aria-label="${label}">${esc(config.text)}</textarea>
  <div class="editor-foot"><span id="char-count" class="mono">${Array.from(config.text).length} / 3600</span><span><kbd>Ctrl</kbd> <kbd>Enter</kbd></span></div></section>`;
}
function runActions(config, label, action) {
  const ready = config.text.trim() && config.voice_id && config.reference_id && M(config.model)?.available && (!config.rvc?.enabled || Boolean(config.rvc.model_id));
  return `<div class="actions run-actions"><div class="actions"><label class="muted" for="take-count">Дубли</label>
    <input class="take-input" id="take-count" data-config="takes" type="number" min="1" max="12" value="${config.takes}"></div>
    <span class="estimate" id="estimate" title="Оценка по предыдущим генерациям модели. Загрузка весов и очередь учитываются отдельно.">${icon('clock',14)} ${S.etat?.seconds != null ? '~ '+mon(S.etat.seconds,1)+' с / дубль' : 'Оценка пока недоступна'}</span>
    ${textButton('zap',label,action,'','primary',!ready)}</div>`;
}
function resultTable(rows, type = 'tts') {
  if (!rows.length) return `<div class="table-box">${empty(type==='lab'?'flask':'audio',type==='lab'?'Результатов серии пока нет':'Здесь появятся готовые дубли',
    type==='lab'?'После выполнения они доступны для A/B-сравнения.':'После синтеза выберите дубль для прослушивания.')}</div>`;
  const lab = type==='lab';
  const rvcOnly = type==='rvc' || (lab && S.labRvc);
  const history = type==='history';
  return `<div class="table-box"><table><thead><tr><th>Аудио</th><th>${lab?'Параметры':history?'Текст / модель':'Дубль / модель'}</th><th>Длина</th><th>${history?'Обработка':rvcOnly?'RVC':'Синтез / RVC'}</th><th title="Время обработки / длительность аудио">RTF</th>
    ${lab?(rvcOnly?'':'<th title="Косинусное сходство эмбеддингов Qwen, от −1 до 1">Cosine</th>')+'<th>Оценка</th><th>A/B</th>':''}<th>${history?'Дата':''}</th><th></th></tr></thead><tbody>
    ${rows.map((r)=> {
      resultsById.set(r.id,r);
      const cfg=r.config, info=r.info;
      const title=type==='rvc'?cfg.text:lab?Object.entries(cfg.variation || {}).map(([k,v])=>`${k}=${v}`).join(', ') || cfg.model:history?cfg.text:`Дубль ${cfg.take || r.idx+1}`;
      const params=cfg.rvc?.params;
      const metrics=lab&&rvcOnly&&params ? 'Pitch '+(params.f0up_key>0?'+':'')+params.f0up_key+
        ' · Protect '+mon(params.protect)+' · Index '+mon(params.index_rate) : title;
      const subtitle=lab?(rvcOnly?(cfg.rvc?.name || 'RVC')+' · '+(Rvc.methods[params?.f0method] || params?.f0method || '—'):
        'Дубль '+(cfg.take || r.idx+1)+' · seed '+(cfg.params?.seed ?? '—')):
        ([M(cfg.model)?.name,cfg.rvc?.name].filter(Boolean).join(' → ') || cfg.model);
      const playing=player.asset?.id;
      const processed=r.kind==='cover'?'Готовый кавер':'Дорожка RVC';
      return `<tr class="${playing===r.id || playing===r.id+'-original'?'current':''}"><td><div class="actions">${info.original?`<button class="ghost rvc-ab ${playing===r.id+'-original'?'active':''}" data-action="play-original" data-id="${r.id}" title="Исходная дорожка" aria-label="Прослушать оригинал">A</button><button class="ghost rvc-ab ${playing===r.id?'active':''}" data-action="play-paired" data-id="${r.id}" title="${processed}" aria-label="Прослушать · ${processed}">B</button>`:button('play','Прослушать','play-result',r.id)}</div></td>
      <td><div class="${lab?(rvcOnly?'mono rvc-metrics':'mono ellipsis'):'ellipsis'}" title="${attr(title)}">${esc(metrics)}</div><small>${esc(subtitle)}</small></td>
      <td class="mono">${mon(info.duration,2)} с</td><td class="mono" title="${r.kind==='cover'?'Подготовка, преобразование и сведение кавера':info.cache_hit?(info.original?'Модель RVC уже в памяти':'Эмбеддинг из кэша'):'Модель или кондиционирование загружались'}">${mon(info.elapsed,1)} с</td>
      <td class="mono">${mon(info.rtf,2)}</td>${lab?`${rvcOnly?'':`<td class="mono">${mon(info.similarity,3)}</td>`}
      <td><select aria-label="Оценка дубля" data-rate="${r.id}">${option('', '—',r.rating ?? '')}${[1,2,3,4,5].map((n)=>option(n,n,r.rating)).join('')}</select></td>
      <td><div class="actions">${['A','B'].map((letter)=>`<button type="button" class="ghost ${S.compare[letter]===r.id?'active':''}" data-action="assign-${letter}" data-id="${r.id}" title="Выбрать для слота ${letter}">${letter}</button>`).join('')}</div></td>`:''}
      <td class="mono">${history?time(r.created):''}</td><td><div class="actions">
      <button type="button" class="icon-button ghost ${r.favorite?'active':''}" data-action="favorite" data-id="${r.id}" title="Избранное" aria-label="Избранное" aria-pressed="${r.favorite}">${icon('star')}</button>
      ${button('more','Параметры и экспорт','result-menu',r.id)}</div></td></tr>`;
    }).join('')}</tbody></table></div>`;
}
function ttsPage() {
  const config = S.tts;
  return `<div class="workgrid"><div class="left-pane">${head('tts',textButton('history','История','go-history'))}
    <div class="workspace-inner">${editor(config,'Текст для синтеза')}${runActions(config,'Сгенерировать','generate-tts')}
    <div class="row"><h2 class="section-title">${icon('audio')} Последние дубли</h2><span class="spacer"></span><small class="mono">WAV / MP3</small></div>
    <div id="result-area">${resultTable(S.results.filter((r)=>r.kind==='tts').slice(0,8))}</div></div></div>${inspector(config)}</div>`;
}
function compareAsset(letter) {
  const selected=S.compare[letter] || '';
  const isOriginal=selected.startsWith('@');
  const result=resultsById.get(isOriginal?selected.slice(1):selected);
  if (!result) return null;
  return { asset:resultAsset(result,isOriginal?'original':'output'), label:isOriginal?'Исходная дорожка':Object.values(result.config.variation || {}).join(' / ') || result.config.text };
}
function compareBlock() {
  const baseline=S.labRvc && S.labResults[0]?.info.original ? S.labResults[0].id : '';
  const slots=['A','B'].map((letter)=> {
    const clip=compareAsset(letter);
    return `<button type="button" data-action="compare-${letter}" ${disabled(!clip)}>${icon('play',14)} <code>${letter}</code> <span class="ellipsis">${clip?esc(clip.label):'Выберите дубль'}</span></button>`;
  }).join('');
  return `${baseline?`<div class="row rvc-baseline"><span class="muted">Исходная дорожка</span>
      ${button('play','Прослушать исходник','play-original',baseline)}
      ${textButton('','В A','assign-A','@'+baseline,'ghost')}
      ${textButton('','В B','assign-B','@'+baseline,'ghost')}</div>`:''}
    <div class="compare">${slots}</div>`;
}
function labResults() {
  const rows = [...S.labResults];
  if (S.labRank==='cosine') rows.sort((a,b)=>(b.info.similarity ?? -2)-(a.info.similarity ?? -2));
  if (S.labRank==='rtf') rows.sort((a,b)=>a.info.rtf-b.info.rtf);
  if (S.labRank==='rating') rows.sort((a,b)=>(b.rating||0)-(a.rating||0));
  const table = resultTable(rows,'lab');
  return compareBlock() + table;
}
function labPage() {
  if (S.labRvc) return rvcLabPage();
  const model=M(S.lab.model);
  const parameters = Object.entries(model?.parameters||{}).filter(([key,spec])=>spec.min!=null && key!=='seed');
  return `<div class="workgrid lab-grid"><div class="left-pane">${head('lab',labTabs())}
    <div class="workspace-inner">${editor(S.lab,'Текст для сравнения')}
    <div class="experiment-settings"><div class="row"><h2>Диапазоны параметров</h2><span class="spacer"></span>${button('plus','Добавить диапазон','add-range','',S.ranges.length>=3)}</div>
    ${S.ranges.map((range,index)=>`<div class="range-line">
      <label><span class="field-title">Параметр</span><select style="width:100%" data-sweep="${index}" data-field="parameter">${parameters.map(([key])=>option(key,labels[key]||key,range.parameter)).join('')}</select></label>
      ${[['start','От'],['end','До'],['step','Шаг']].map(([key,label])=>`<label><span class="field-title">${label}</span><input style="width:100%" aria-label="${label}" type="number" step="any" data-sweep="${index}" data-field="${key}" value="${range[key]}"></label>`).join('')}
      ${button('trash','Удалить диапазон','remove-range',index,S.ranges.length===1)}</div>`).join('')}
    <div class="row toolbar"><label class="muted"><input type="checkbox" data-config="similarity" ${S.lab.similarity?'checked':''} ${disabled(!model?.similarity)}> Сходство по эмбеддингу Qwen</label>
    <span class="muted" title="Косинус зависит от записи, речи и модели. Значение не является процентом.">${icon('info',13)}</span></div></div>
    ${runActions(S.lab,S.bench?'Запустить бенчмарк':'Поставить серию в очередь','generate-lab')}
    ${labOutput()}</div></div>${inspector(S.lab)}</div>`;
}
function voicesPage() {
  const voice = V(S.voice) || S.voices[0];
  S.voice = voice?.id || '';
  const accounts = S.voices.map((v)=>`<button class="voice-entry" type="button" aria-pressed="${v.id===S.voice}" data-action="pick-voice" data-id="${v.id}">${icon('mic')}<span>${esc(v.name)}<small>${v.references.length} · референсы</small></span></button>`).join('');
  return `${head('voices',textButton('plus','Новый голос','new-voice','','primary'))}
  <div class="voices-grid"><div class="voice-list"><div class="section-label">Профили</div>${accounts || '<p class="note">Голосов пока нет</p>'}</div>
    <div class="workspace-inner">${voice?`<div class="row"><h2>${esc(voice.name)}</h2><span class="spacer"></span>
    ${button('edit','Редактировать голос','edit-voice',voice.id)}${button('trash','Удалить профиль','delete-voice',voice.id)}</div>
    ${voice.notes?`<p class="note">${esc(voice.notes)}</p>`:''}
    <div class="toolbar"><h3>Референсы</h3></div>
    <label class="dropzone" tabindex="0">${icon('upload',21)}<b>Перетащите аудио или выберите файлы</b><span>OGG, WAV, MP3, FLAC и другие форматы FFmpeg</span>
      <input id="upload" type="file" accept="audio/*,.ogg,.opus,.m4a,.flac,.webm,.aac,.aiff" multiple hidden></label>
    ${voice.references.map((r)=>`<div class="ref-card"><div class="row"><div><h3>${esc(r.name)}</h3><span class="mono muted">${mon(r.info.duration,2)} с · ${r.info.sample_rate/1000} кГц · ${r.info.channels} кан. · ${esc(r.info.codec)}</span></div>
      <div class="actions">${button('play','Прослушать выбранный фрагмент','play-reference',r.id)}${button('scissors','Обрезка и транскрипция','edit-reference',r.id)}${button('trash','Удалить референс','delete-reference',r.id)}</div></div>
      <div class="row"><small>${r.transcript?'Транскрипция сохранена':'Без транскрипции'}</small><small class="mono">${mon(r.start,2)} – ${mon(r.end,2)} с</small></div></div>`).join('')}`:
    empty('mic','Добавьте первый голос','Создайте профиль и загрузите референс для клонирования.')}</div></div>`;
}
function scriptMixes() {
  const mixes=S.projectJobs.filter((job)=>job.has_mix);
  if (!mixes.length) return '';
  return `<div class="table-box"><table><thead><tr><th>Готовые сборки</th><th>Дата</th><th>Экспорт</th></tr></thead><tbody>${mixes.map((job)=>`
    <tr><td>${button('play','Прослушать дорожку','play-mix',job.id)} ${esc(job.title)}</td><td class="mono">${time(job.created)}</td><td class="actions">
    <a class="button" href="/api/jobs/${job.id}/audio/wav?download=1" download>WAV</a>
    <a class="button" href="/api/jobs/${job.id}/audio/mp3?download=1" download>MP3</a>
    <a class="button" href="/api/jobs/${job.id}/timings" download>Remotion JSON</a> <a class="button" href="/api/jobs/${job.id}/segments" download>Реплики ZIP</a></td></tr>`).join('')}</tbody></table></div>`;
}
function scriptsPage() {
  const project = S.script;
  return `<div class="workgrid wide-right"><div class="left-pane">${head('scripts',textButton('plus','Новый','new-project')+textButton('bookmark','Сохранить','save-project'))}
    <div class="workspace-inner">
    <div class="toolbar" style="padding-top:0"><select id="projects" aria-label="Сценарии">${option('','Новый сценарий',project.id || '')}${S.projects.map((p)=>option(p.id,p.title,project.id)).join('')}</select>
      <input id="project-title" maxlength="120" value="${attr(project.title)}" aria-label="Название сценария">
      <span class="spacer"></span>${button('trash','Удалить сценарий','delete-project','',!project.id)}</div>
    <div class="toolbar">${textButton('split','Разбить текст','split-script')}${textButton('plus','Добавить реплику','add-line')}
      <span class="spacer"></span><label class="muted"><input id="normalize" type="checkbox" ${project.normalize?'checked':''}> −16 LUFS</label>
      <label class="muted">FPS <input type="number" id="fps" min="1" max="120" value="${project.fps}" style="width:56px"></label></div>
    <div class="table-box">${project.lines.length?project.lines.map((line,index)=>{
      const result = line.result_id;
      return `<section class="script-line ${index===project.selected?'selected':''}"><div class="line-number">
        <button type="button" class="icon-button ghost mono" title="Параметры реплики" data-action="select-line" data-id="${index}">${String(index+1).padStart(2,'0')}</button>
        ${button('arrowUp','Переместить вверх','line-up',index,index===0)}${button('arrowDown','Переместить вниз','line-down',index,index===project.lines.length-1)}</div>
        <textarea data-line="${index}" data-field="text" maxlength="3600" placeholder="Текст реплики" aria-label="Текст реплики ${index+1}">${esc(line.text)}</textarea>
        <div class="line-meta"><select data-line="${index}" data-field="voice_id" aria-label="Голос реплики">${option('','Голос',line.voice_id)}
          ${S.voices.map((v)=>option(v.id,v.name,line.voice_id)).join('')}</select>
        <label class="muted">Пауза <input data-line="${index}" data-field="pause_ms" type="number" min="0" max="30000" step="1" value="${line.pause_ms}" aria-label="Пауза после реплики, мс"> мс</label>
        <div class="actions">${button('play','Прослушать реплику','script-play',index,!result)}${button('repeat','Сгенерировать только эту реплику','script-line',index)}
        ${button('activity','Повторить RVC из сохранённого дубля','script-rvc',index,!result || rvcLineMode(line)==='off' || (rvcLineMode(line)==='inherit'&&!project.rvc?.enabled))}
        ${result?`<a href="/api/results/${result}/audio/wav?download=1" download class="button ghost" title="Скачать реплику WAV">${icon('download',13)}</a>`:''}
        ${button('trash','Удалить реплику','remove-line',index)}</div></div></section>`;
    }).join(''):empty('files','Сценарий пуст','Вставьте длинный текст или добавьте реплики вручную.')}</div>
    <div class="toolbar"><span class="mono muted">${project.lines.length} репл.</span><span class="spacer"></span>${textButton('layers','Собрать дорожку','render-script','','primary',!project.lines.length)}</div>
    <div id="script-mixes">${scriptMixes()}</div>
    </div></div>${inspector(current(),true)}</div>`;
}
function historyResults() {
  const query = S.search.trim().toLocaleLowerCase('ru');
  const results = S.results.filter((r)=>(!S.favorite || r.favorite) &&
    (!query || [r.config.text,r.config.voice_name,M(r.config.model)?.name,r.config.rvc?.name].join(' ').toLocaleLowerCase('ru').includes(query)));
  return resultTable(results,'history');
}
function historyPage() {
  return `${head('history',textButton('list','Очередь','queue'))}<div class="workspace-inner"><div class="toolbar" style="padding-top:0">
    <div class="segmented"><button type="button" data-action="history-filter" data-id="all" aria-pressed="${!S.favorite}">Все</button>
    <button type="button" data-action="history-filter" data-id="favorites" aria-pressed="${S.favorite}">${icon('star',13)} Избранное</button></div>
    <span class="spacer"></span><label class="actions">${icon('search')} <input id="history-search" value="${attr(S.search)}" placeholder="Поиск по тексту, голосу или модели" size="31"></label></div>
    <div id="result-area">${historyResults()}</div><div class="toolbar">${textButton('down','Загрузить ещё','more-results')}</div></div>`;
}
function modelsPage() {
  return `${head('models',textButton('cpu','Выгрузить из памяти','unload-model','', '', !S.worker || S.jobs.some((j)=>j.status==='running')))}
    <div class="workspace-inner"><h2>Локальные модели</h2><div class="table-box model-table"><table><thead><tr><th>Модель</th><th>Состояние</th><th>Веса</th><th>Функции</th><th>Лицензия</th></tr></thead>
    <tbody>${S.models.map((m)=>`<tr><td><strong>${esc(m.name)}</strong></td><td class="${m.available?'status-done':'muted'}">${S.worker===m.id?'В памяти':m.available?'Установлена':'Недоступна'}</td>
    <td class="mono">${m.disk_bytes?mon(m.disk_bytes/(1024**3),2)+' ГиБ':'—'}</td><td>${esc(m.description)}</td>
    <td><a class="link" href="${attr(m.link)}">${esc(m.license)} ${icon('external',12)}</a></td></tr>`).join('')}</tbody></table></div>
    ${Rvc.models(S.rvc.registry)}
    <div class="row"><h2>Разделение песен</h2><span class="spacer"></span>${textButton('repeat','Проверить','cover-check')}</div>
    <div class="table-box model-table"><table><thead><tr><th>Модель</th><th>Состояние</th><th>Веса</th><th>Функции</th></tr></thead><tbody>
    <tr><td><strong>Hybrid Demucs</strong></td><td class="${S.cover.model.available?'status-done':'muted'}">${S.cover.model.available?'Установлена':'Требуется установка'}</td>
    <td class="mono">${S.cover.model.size_bytes?mon(S.cover.model.size_bytes/1024**2,1)+' МиБ':'—'}</td><td>Вокал и инструментал · CPU</td></tr></tbody></table></div>
    ${S.cover.model.available?'':'<p class="note">В каталоге Voice Studio запустите <code>./install-cover</code>.</p>'}
    <h2>Кандидаты для расширения</h2><div class="table-box model-table"><table><thead><tr><th>Проект</th><th>Режим</th><th>Совместимость и условия</th></tr></thead>
    <tbody>${candidate.map(([name,mode,note,link])=>`<tr><td><a class="link" href="${link}">${name} ${icon('external',12)}</a></td><td>${mode}</td><td>${note}</td></tr>`).join('')}</tbody></table></div></div>`;
}
function queueTable() {
  if (!S.jobs.length) return empty('list','Очередь пуста');
  return `<div class="table-box queue-detail"><table><thead><tr><th>Задача</th><th>Состояние</th><th>Дубли / реплики</th><th>Время</th><th></th></tr></thead><tbody>
    ${S.jobs.map((j)=>`<tr><td><div class="ellipsis" title="${attr(j.title)}">${esc(j.title)}</div></td><td class="status-${j.status}" title="${attr(j.error || '')}">${j.status==='running'?esc(stages[j.stage] || 'Подготовка'):statuses[j.status]}</td>
      <td class="mono"><progress value="${j.completed}" max="${j.total}"></progress> ${j.completed}/${j.total}</td>
      <td class="mono" data-elapsed="${j.id}">${j.started?clock((j.ended||Date.now()/1000)-j.started):'—'}</td>
      <td class="actions">${j.error?button('info','Подробнее об ошибке','job-error',j.id):''}${['queued','running'].includes(j.status)?button('x','Отменить задачу','cancel-job',j.id):''}
      ${['experiment','benchmark','rvc_experiment'].includes(j.kind)?button('flask','Показать серию','open-experiment',j.id):''}
      ${j.has_mix?button('play','Прослушать дорожку','play-mix',j.id):''}</td></tr>`).join('')}</tbody></table></div>`;
}
const renderPage = { tts:ttsPage, design:voiceDesignPage, v2v:v2vPage, cover:coverPage, voices:voicesPage, lab:labPage, scripts:scriptsPage, history:historyPage, models:modelsPage };
let player;
function dock() {
  const node=$('#dock');
  node.className='dock';
  node.innerHTML=`<div class="dock-head" role="tablist">
    <button type="button" role="tab" class="ghost" aria-selected="${S.dock==='player'}" data-action="open-player">${icon('audio',14)} Плеер</button>
    <button type="button" role="tab" class="ghost" aria-selected="${S.dock==='queue'}" data-action="queue">${icon('list',14)} Очередь</button>
    <span class="spacer"></span><span class="dock-meta">${S.dock==='queue'?'Последние задачи':player?.asset?'Аудиодорожка':''}</span></div>
    <div id="dock-content" class="dock-content"></div>`;
  if (!player) player = new Player($('#dock-content'),$('#audio'),toast,button,esc);
  else player.node=$('#dock-content');
  if (S.dock==='player') player.mount();
  else player.node.innerHTML=queueTable();
}
function render() {
  const area=$('#workspace');
  const position=area.scrollTop;
  const left=$('.left-pane',area)?.scrollTop;
  const right=$('.inspector',area)?.scrollTop;
  chrome();
  area.innerHTML=renderPage[S.page]();
  area.scrollTop=position;
  if(left && $('.left-pane',area)) $('.left-pane',area).scrollTop=left;
  if(right && $('.inspector',area)) $('.inspector',area).scrollTop=right;
  if (!player) dock();
  if (S.page==='tts' || (S.page==='lab'&&!S.labRvc)) scheduleEstimate();
}
function refreshResults() {
  const area=$('#result-area');
  if (!area) return;
  if (S.page==='tts') area.innerHTML=resultTable(S.results.filter((r)=>r.kind==='tts').slice(0,8));
  if (S.page==='design') area.innerHTML=voiceDesignResults();
  if (S.page==='lab') area.innerHTML=labResults();
  if (S.page==='history') area.innerHTML=historyResults();
  if (S.page==='v2v') area.innerHTML=rvcRows();
  if (S.page==='cover') area.innerHTML=coverResults();
}
function modal(title,body,commit,submit='Сохранить') {
  const dialog=$('#dialog');
  if (dialog.open) dialog.close();
  dialog.innerHTML=`<form><header class="dialog-head"><h2>${esc(title)}</h2>${button('x','Закрыть','close-dialog')}</header>
    <div class="dialog-body">${body}</div><div class="dialog-foot"><button type="button" class="ghost" data-action="close-dialog">Закрыть</button>
    ${commit?`<button type="submit" class="primary">${esc(submit)}</button>`:''}</div></form>`;
  $('form',dialog).onsubmit=async(event)=>{
    event.preventDefault();
    if (!commit) return;
    const submitButton=$('button[type=submit]',dialog);
    submitButton.disabled=true;
    try { await commit(new FormData(event.currentTarget)); dialog.close(); }
    catch(error) { toast(error.message,true); submitButton.disabled=false; }
  };
  dialog.showModal();
}
const named = (label,name,value='',limit=100,required=true) => input(label,`<input name="${name}" maxlength="${limit}" value="${attr(value)}" ${required?'required':''}>`);
function confirm(title,description,callback) {
  modal(title,`<p class="muted">${esc(description)}</p>`,callback,'Удалить');
}
function voiceEditor(id) {
  const voice=V(id);
  modal(voice?'Настройки голоса':'Новый голос',named('Название','name',voice?.name)+
    input('Заметки',`<textarea rows="3" name="notes" maxlength="2000">${esc(voice?.notes)}</textarea>`),async(form)=>{
    const saved=await api('/voices'+(voice?'/'+id:''),voice?'PATCH':'POST',Object.fromEntries(form));
    S.voice=saved.id;
    await loadLists();
    navigate('voices');
    render();
  });
}
function refById(id) { return S.voices.flatMap((v)=>v.references).find((r)=>r.id===id); }
function refEditor(id) {
  const ref=refById(id);
  if (!ref) return;
  modal('Обрезка и транскрипция',named('Имя записи','name',ref.name,240)+`<div class="grid-fields">${[['start','Начало, с'],['end','Конец, с']].map(([key,label])=>
    input(label,`<input required type="number" name="${key}" min="0" max="${ref.info.duration}" step="any" value="${ref[key]}">`)).join('')}</div>
    <audio controls preload="metadata" style="width:100%" src="/api/references/${ref.id}/audio"></audio>
    <a class="link" href="/api/references/${ref.id}/original" download>Скачать оригинал</a>
    <p class="note">Длина исходника ${mon(ref.info.duration,3)} с. В генерации используется выбранный диапазон.</p>
    ${input('Транскрипция выбранного диапазона',`<textarea rows="4" name="transcript" maxlength="16000">${esc(ref.transcript)}</textarea>`)}`,async(form)=>{
    const values=Object.fromEntries(form);
    await api('/references/'+id,'PATCH',{...values,start:Number(values.start),end:Number(values.end)});
    await loadLists(); render(); toast('Референс обновлён');
  });
}
function resultMenu(id) {
  const result=resultsById.get(id);
  if (!result) return;
  const cfg=result.config;
  if(result.kind==='cover') {
    modal('Кавер и экспорт',`<div class="ellipsis" title="${attr(cfg.text)}">${esc(cfg.text)}</div>
      ${coverTrackList(result)}<div class="toolbar">${textButton('repeat','Использовать настройки','cover-reuse',id)}</div>`);
    return;
  }
  const paired=result.info.original;
  const params=Object.entries(cfg.rvc?.params || cfg.params || {}).map(([k,v])=>esc(k)+'='+esc(v)).join(' · ');
  modal('Дубль и экспорт',`<div class="ellipsis" title="${attr(cfg.text)}">${esc(cfg.text)}</div>
    <div class="mono muted">${esc(cfg.rvc?.name || M(cfg.model)?.name || cfg.model)} · ${mon(result.info.duration,2)} с · RTF ${mon(result.info.rtf)}${cfg.params?.seed!=null?' · seed '+cfg.params.seed:''}</div>
    ${paired?`<div class="row"><span class="field-title">A · Исходник</span><span class="spacer"></span>
      ${button('play','Прослушать оригинал','play-original',id)}${rvcDownloadLinks(result,true)}</div>`:''}
    <div class="row"><span class="field-title">${paired?'B · RVC':'Дорожка'}</span><span class="spacer"></span>
      ${button('play','Прослушать результат','play-paired',id)}${rvcDownloadLinks(result)}</div>
    <div class="toolbar">${cfg.params?textButton('repeat','Повторить настройки','reuse-result',id):''}
    ${textButton('activity',paired?'Повторить RVC':'Применить RVC','rvc-rerun',id)}</div>
    <details><summary>Параметры</summary><p class="mono note">${params}</p></details>`);
}
function modelImporter() {
  modal('Импорт модели RVC',`
    ${input('Модель .pth или ZIP','<input required type="file" name="model" accept=".pth,.zip">')}
    ${input('Индекс .index (при наличии)','<input type="file" name="index" accept=".index">')}
    ${named('Название','title','',100,false)}
    ${named('Источник','source','',180,false)}
    <p class="note">В ZIP должен быть один файл .pth и не более одного .index.</p>`,async(form)=>{
    const file=form.get('model');
    const index=form.get('index');
    if (!file?.size) throw new Error('Выберите модель .pth или ZIP.');
    if (index?.size && file.name.toLowerCase().endsWith('.zip')) throw new Error('Для ZIP поместите индекс в архив или добавьте его после импорта.');
    const query=new URLSearchParams({name:file.name,title:form.get('title'),source:form.get('source')});
    const model=await api('/rvc/models/import?'+query,'POST',file);
    if (index?.size) {
      try { await api('/rvc/models/'+model.id+'/index?name='+encodeURIComponent(index.name),'POST',index); }
      catch(error) { toast('Модель сохранена · '+error.message,true); }
    }
    await loadRvc();render();toast('Модель RVC добавлена');
  },'Импортировать');
}
function indexImporter(id) {
  const model=S.rvc.registry.models.find((m)=>m.id===id);
  if (!model) return;
  modal('Индекс RVC · '+model.name,input('Файл .index','<input type="file" name="index" accept=".index" required>'),async(form)=>{
    const file=form.get('index');
    if (!file?.size) throw new Error('Выберите файл .index.');
    await api('/rvc/models/'+id+'/index?name='+encodeURIComponent(file.name),'POST',file);
    await loadRvc();render();toast('Индекс RVC добавлен');
  },'Проверить и добавить');
}
function rvcModelInfo(id) {
  const model=S.rvc.registry.models.find((m)=>m.id===id);
  if (!model) return;
  modal(model.name,`
    <div><span class="field-title">Путь к весам</span><p class="mono wrap-path">${esc(model.weights)}</p></div>
    <div><span class="field-title">Путь к индексу</span><p class="mono wrap-path">${esc(model.index_path || '—')}</p></div>
    <p class="${model.compatible?'muted':'error'}">${esc(model.meta.error || 'Проверка безопасной загрузки пройдена.')}</p>`);
}
function rerunRvc(id) {
  const result=resultsById.get(id);
  if (!result) return;
  S.rvc.modal.config=asRvcConfig(result.config.rvc,firstRvc());
  modal('Применить RVC к дублю',`
    ${input('Исходная дорожка',`<select name="track">${option('original','Исходный дубль','original')}${option('output','Текущая дорожка','original')}</select>`)}
    <div id="rvc-modal-controls">${Rvc.controls('modal',rvcConfig('modal'),S.rvc.registry,false)}</div>`,async(form)=>{
    const config=rvcConfig('modal');
    if (!config.model_id) throw new Error('Выберите модель RVC.');
    await api('/results/'+id+'/rvc','POST',{track:form.get('track'),rvc:rvcPayload(config,true)});
    navigate('v2v');toast('Преобразование добавлено в очередь');
  },'Преобразовать');
}
async function runRvc(scope) {
  const cfg=rvcConfig(scope);
  const picker=S.rvc[scope];
  if (!picker.source || !cfg.model_id) throw new Error('Выберите исходную дорожку и модель RVC.');
  const payload={source:picker.source,rvc:rvcPayload(cfg,true)};
  const series=scope==='lab';
  if (series) Object.assign(payload,{model_ids:picker.model_ids.length?picker.model_ids:[cfg.model_id],
    f0_methods:picker.f0_methods.length?picker.f0_methods:[cfg.params.f0method],ranges:picker.ranges});
  const result=await api(series?'/rvc/experiments':'/rvc/convert','POST',payload);
  if (series) {
    S.lastRvcLab=S.labJob=result.id; S.labResults=[]; S.compare={};
    render();
  }
  toast('В очереди · '+result.total+' вариант(а)');
}
function changeRvcValue(event, change=false) {
  const node=event.target;
  const scope=node.dataset.rvcScope;
  if (!scope) return;
  const config=rvcConfig(scope);
  const parameter=node.dataset.rvcParam;
  const field=node.dataset.rvcConfig;
  if (parameter) {
    if (node.type==='number' && (node.value==='' || !node.validity.valid)) {
      if(change)node.value=config.params[parameter];
      return;
    }
    config.params[parameter]=parameter==='f0method'?node.value:Number(node.value);
  } else if (field && change) {
    config[field]=node.type==='checkbox'?node.checked:node.value;
    if (field==='model_id' && !S.rvc.registry.models.find((m)=>m.id===config.model_id)?.has_index) config.params.index_rate=0;
  }
  if (scope==='tts') draft();
  if (scope==='line') current().rvc_mode='override';
  if (!change || (!field && parameter!=='f0method')) return;
  if (scope==='modal') $('#rvc-modal-controls').innerHTML=Rvc.controls(scope,config,S.rvc.registry,false);
  else {
    if (scope==='tts' && field==='enabled') S.rvc.folded.tts=true;
    if (scope==='script' && field==='enabled') S.rvc.folded.script=true;
    if (scope==='lab') clearUnavailableIndexRange();
    render();
  }
}
function clearUnavailableIndexRange() {
  const ids=S.rvc.lab.model_ids.length?S.rvc.lab.model_ids:[rvcConfig('lab').model_id];
  if (ids.some((id)=>!S.rvc.registry.models.find((m)=>m.id===id)?.has_index)) {
    S.rvc.lab.ranges=S.rvc.lab.ranges.filter((range)=>range.parameter!=='index_rate');
  }
}
async function loadLists() {
  [S.voices,S.presets,S.projects] = await Promise.all([api('/voices'),api('/presets'),api('/projects')]);
  prepare(S.tts); prepare(S.lab);
}
async function loadResults() {
  const count=S.resultLimit;
  const pages=await Promise.all(Array.from({length:Math.ceil(count/100)},(_,index)=>api('/results?offset='+index*100+'&limit=100')));
  S.results=pages.flat(); S.noMore=S.results.length<count;
  S.results.forEach((result)=>resultsById.set(result.id,result));
}
async function loadLab() {
  const job=S.labJob;
  const results=job ? await api('/results?job='+job) : [];
  if (S.labJob===job) S.labResults=results;
}
async function loadProjectJobs() {
  const active=S.script.id;
  const jobs=active?await api('/projects/'+active+'/jobs'):[];
  if (active===S.script.id) S.projectJobs=jobs;
}
async function upload(files) {
  if (!S.voice || !files.length) return;
  const profile=S.voice;
  let success=0;
  for (const file of files) {
    try { await api('/voices/'+profile+'/references?name='+encodeURIComponent(file.name),'POST',file); success++; }
    catch(error) { toast(file.name+' · '+error.message,true); }
  }
  await loadLists(); render();
  if (success) toast('Загружено файлов · '+success);
}
let estimator;
function scheduleEstimate() {
  clearTimeout(estimator);
  const target=current();
  if (!target?.text.trim() || !target.reference_id || target.rvc?.enabled) return;
  estimator=setTimeout(async()=>{
    try {
      const value=await api('/estimate','POST',target);
      if (current()!==target) return;
      S.etat=value;
      const out=$('#estimate');
      if (out) out.innerHTML=icon('clock',14)+(value.seconds!=null?' ~ '+mon(value.seconds,1)+' с / дубль':' Оценка пока недоступна');
    } catch { /* The submission reports invalid input. */ }
  },320);
}
function rangeDefaults(parameter) {
  if (parameter==='temperature') return defaultsRange();
  if (parameter==='threads') {
    const max=M(S.lab.model)?.parameters.threads.max || 4;
    return { parameter, start:Math.min(2,max),end:Math.min(6,max),step:2 };
  }
  const spec=M(S.lab.model).parameters[parameter];
  const step = Math.max(spec.step, Number(((spec.max-spec.min)/5).toFixed(spec.step===1?0:2)));
  return {parameter,start:spec.min,end:spec.max,step};
}
async function generate(mode) {
  const cfg=mode==='tts'?S.tts:S.lab;
  if (!cfg.text.trim() || !cfg.reference_id) throw new Error('Введите текст и выберите референс.');
  const result=await api(mode==='tts'?'/tts':S.bench?'/benchmarks':'/experiments','POST',
    mode==='tts'?cfg:{...cfg,ranges:S.ranges});
  if (mode!=='tts') { S.lastTtsLab=S.labJob=result.id; S.labResults=[]; S.compare={}; }
  toast('В очереди · '+result.total+' дубл.'+(result.eta==null?'':' · ~ '+mon(result.eta,1)+' с синтеза'));
  if (mode!=='tts') render();
}
function newLine(text='') {
  const id=typeof crypto.randomUUID==='function'?crypto.randomUUID():Date.now().toString(36)+Math.random().toString(36).slice(2);
  const {rvc, ...original}=structuredClone(S.tts);
  return prepare({...original,text,id,pause_ms:300,result_id:'',rvc_mode:'inherit'});
}
function splitScript() {
  const separator='<select name="method"><option value="lines">Новая строка</option><option value="sentences">Границы предложений</option></select>';
  modal('Разбить текст на реплики','<textarea required name="text" rows="8" aria-label="Исходный текст" placeholder="Вставьте сценарий…"></textarea>'+input('Разделитель',separator),async(form)=>{
    const text=String(form.get('text')).trim();
    const lines=form.get('method')==='lines'?text.split(/\r?\n+/):
      [...new Intl.Segmenter('ru',{granularity:'sentence'}).segment(text)].map((item)=>item.segment);
    const scripts=lines.map((line)=>line.trim()).filter(Boolean);
    if (scripts.length+S.script.lines.length>96 || scripts.some((line)=>Array.from(line).length>3600))
      throw new Error('До 96 реплик по 3600 символов в одном сценарии.');
    S.script.selected=S.script.lines.length;
    S.script.lines.push(...scripts.map(newLine)); render();
  },'Добавить реплики');
}
async function saveProject(silent = false) {
  const project=S.script;
  const response=await api('/projects'+(project.id?'/'+project.id:''),project.id?'PUT':'POST',{title:project.title,lines:project.lines,settings:{fps:project.fps,normalize:project.normalize,rvc:project.rvc || null}});
  project.id=response.id;
  S.projects=await api('/projects');
  if (!silent) { render(); toast('Сценарий сохранён'); }
  return response.id;
}
async function selectProject(id) {
  const project=S.projects.find((p)=>p.id===id);
  S.script=project?{...blankProject(),...structuredClone(project),...project.settings}:blankProject();
  S.script.lines.forEach((line)=>prepare(line,false));
  await loadProjectJobs();
  await syncProjectResults();
  render();
}
async function syncProjectResults() {
  const project=S.script;
  const completed=S.projectJobs.filter((job)=>job.status==='done').slice(0,20);
  if (!completed.length) return;
  const batches=await Promise.all(completed.map((job)=>api('/results?job='+job.id)));
  if (S.script!==project) return;
  const results=batches.flat();
  results.forEach((item)=>resultsById.set(item.id,item));
  for (const line of project.lines) {
    const match=results.find((r)=>r.config.line_id===line.id && r.config.text===line.text);
    if (match) line.result_id=match.id;
  }
}
async function submitScript(index, onlyRvc = false) {
  const project=S.script;
  const line=Number.isInteger(index)?project.lines[index]:null;
  const project_id=await saveProject(true);
  const lines=(line?[line]:project.lines).map((currentLine)=>{
    const mode=rvcLineMode(currentLine);
    const {rvc,...snapshot}=currentLine;
    if (mode==='off') snapshot.rvc=null;
    if (mode==='override') snapshot.rvc=rvcPayload(asRvcConfig(rvc,firstRvc()),true);
    if (line) {
      snapshot.regenerate=!onlyRvc;
      snapshot.reconvert=onlyRvc;
    }
    return snapshot;
  });
  const response=await api('/scripts','POST',{project_id,title:project.title,normalize:project.normalize,fps:project.fps,
    rvc:rvcPayload(rvcConfig('script')),mix:!line,lines});
  render(); toast(line?'Реплика поставлена в очередь':'Сценарий в очереди · '+response.total+' репл.');
}
function play(asset,resume=false) {
  S.dock='player'; dock(); player.load(asset,true,resume); refreshResults();
}
function openLab(job) {
  const kind=S.jobs.find((entry)=>entry.id===job)?.kind;
  if(kind) S.labRvc=kind==='rvc_experiment';
  if(S.labRvc) S.lastRvcLab=job;
  else S.lastTtsLab=job;
  S.labJob=job;
  S.compare={};
  return loadLab().then(()=>{ navigate('lab'); if(S.page==='lab') render(); });
}
async function favorite(id) {
  const result=resultsById.get(id);
  if (!result) return;
  const response=await api('/results/'+id,'PATCH',{favorite:!result.favorite});
  result.favorite=response.favorite;
  refreshResults();
}
const actions = {
  'voice-design-run':runVoiceDesign,
  'vd-example':(value)=>{S.design.description=value;render();},
  'vd-save':saveVoiceDesign,
  'go-history':()=>navigate('history'), 'go-models':()=>navigate('models'),
  'cover-mode':(mode)=>{S.cover.mode=mode;render();},
  'cover-check':async()=>{S.cover.model=await api('/cover/status');render();
    toast(S.cover.model.available?'Hybrid Demucs готов':'Веса пока не найдены',!S.cover.model.available);},
  'cover-run':runCover,
  'cover-play-input':(track)=>{
    const item=S.rvc.inputs.find((entry)=>entry.id===S.cover[track]);
    if(item)play({url:`/api/rvc/inputs/${item.id}/audio`,title:item.name,duration:item.info.duration,id:item.id});
  },
  'cover-play-track':(value)=>{
    const [id,track]=value.split(':');
    const result=resultsById.get(id);
    if(!result || !coverTracks[track])return;
    if($('#dialog').open)$('#dialog').close();
    const previous=player?.asset?.id;
    play({url:`/api/results/${id}/cover/${track}/wav`,title:`${coverTracks[track]} · ${result.config.text}`,id:`${id}-cover-${track}`},
      previous===id || previous===`${id}-original` || previous?.startsWith(`${id}-cover-`));
  },
  'cover-reuse':(id)=>{
    const result=resultsById.get(id);
    if(!result)return;
    const {mode,source,instrumental,rvc,mix}=result.config;
    Object.assign(S.cover,{mode,mix:{...mix},result:id,[mode==='song'?'song':'vocals']:source.id});
    if(instrumental)S.cover.instrumental=instrumental.id;
    for(const item of [source,instrumental].filter(Boolean)) {
      if(!S.rvc.inputs.some((entry)=>entry.id===item.id))S.rvc.inputs.push({id:item.id,name:item.title,info:item.info});
    }
    S.rvc.cover.config=asRvcConfig(rvc,firstRvc());
    if($('#dialog').open)$('#dialog').close();
    navigate('cover');render();
  },
  'rvc-import':modelImporter, 'rvc-index':indexImporter, 'rvc-model-info':rvcModelInfo, 'rvc-rerun':rerunRvc,
  'rvc-run':()=>runRvc('v2v'), 'rvc-series':()=>runRvc('lab'),
  'rvc-source-tab':(state)=>{
    const [scope,tab]=state.split(':');
    if(S.rvc[scope].tab!==tab)Object.assign(S.rvc[scope],{tab,source:null});
    render();
  },
  'rvc-play-source':(scope)=>{const asset=rvcSourceAsset(scope);if(asset)play(asset);},
  'play-original':(id)=>{const result=resultsById.get(id);if(result){if($('#dialog').open)$('#dialog').close();play(resultAsset(result,'original'),true);}},
  'play-paired':(id)=>{const result=resultsById.get(id);if(result){if($('#dialog').open)$('#dialog').close();play(resultAsset(result),true);}},
  'rvc-add-range':()=>{
    const lab=S.rvc.lab;
    const ids=lab.model_ids.length?lab.model_ids:[rvcConfig('lab').model_id];
    const available=ids.every((id)=>S.rvc.registry.models.find((m)=>m.id===id)?.has_index);
    const next=['f0up_key','protect',...(available?['index_rate']:[])].find((key)=>!lab.ranges.some((r)=>r.parameter===key));
    if(next){lab.ranges.push(rvcRangeDefault(next));render();}
  },
  'rvc-remove-range':(id)=>{S.rvc.lab.ranges.splice(Number(id),1);render();},
  'rvc-preset':()=>modal('Новый пресет RVC',named('Название','name','',80),async(form)=>{
    await api('/presets','POST',{name:form.get('name'),config:{model:'rvc',rvc:rvcPayload(rvcConfig('v2v'),true)}});
    await loadLists();render();toast('Пресет RVC сохранён');
  }),
  'rvc-delete-preset':()=>{
    const id=$('#rvc-preset')?.value;
    if(!id)throw new Error('Выберите пресет.');
    confirm('Удалить пресет RVC?','Пресет исчезнет из списка настроек.',async()=>{
      await api('/presets/'+id,'DELETE');await loadLists();render();
    });
  },
  'shortcuts':()=>modal('Горячие клавиши',`<div class="row"><kbd>Ctrl</kbd><kbd>Enter</kbd><span>Запустить обработку</span></div>
    <div class="row"><kbd>Space</kbd><span>Пуск и пауза в плеере</span></div>
    <div class="row"><kbd>Esc</kbd><span>Закрыть диалог</span></div>
    <div class="row"><kbd>←</kbd><kbd>→</kbd><span>Перемотка, когда выбрана аудиоволна</span></div>`),
  'clear-text':()=>{current().text='';draft();render();$('#editor')?.focus();},
  'reset-params':()=>{current().params=defaults(current().model);draft();render();},
  'clone-mode':(id)=>{current().params.mode=id;draft();render();},
  'new-voice':()=>voiceEditor(), 'edit-voice':voiceEditor, 'pick-voice':(id)=>{S.voice=id;render();},
  'delete-voice':(id)=>confirm('Удалить голос?','Профиль «'+V(id)?.name+'» и его референсы исчезнут из библиотеки. Готовые дубли сохранятся.',async()=>{
    await api('/voices/'+id,'DELETE'); await loadLists(); render(); }),
  'edit-reference':refEditor,
  'delete-reference':(id)=>confirm('Удалить референс?','Запись исчезнет из профиля.',async()=>{
    await api('/references/'+id,'DELETE'); await loadLists(); render(); }),
  'play-reference':(id)=>{const reference=refById(id);if(reference) play(referenceAsset(reference,true));},
  'play-result':(id)=>{const result=resultsById.get(id);if(result) play(resultAsset(result));},
  'play-mix':(id)=>{const job=[...S.jobs,...S.projectJobs].find((item)=>item.id===id);if(job) play(mixAsset(job));},
  'result-menu':resultMenu, favorite,
  'reuse-result':(id)=>{const result=resultsById.get(id);if(!result)return;S.tts=prepare({...structuredClone(result.config),takes:1});
    draft();$('#dialog').close();navigate('tts');if(S.page==='tts')render();},
  'save-preset':()=>modal('Новый пресет',named('Название','name','',80),async(form)=>{
    const {model,voice_id,reference_id,language,params,rvc}=current();
    await api('/presets','POST',{name:form.get('name'),config:{model,voice_id,reference_id,language,params,rvc:rvc || rvcDefaults(firstRvc())}});
    await loadLists();render();toast('Пресет сохранён');}),
  'delete-preset':()=>{const id=$('#preset-select')?.value;if(!id)throw new Error('Сначала выберите пресет.');
    confirm('Удалить пресет?','Он исчезнет из списка настроек.',async()=>{await api('/presets/'+id,'DELETE');await loadLists();render();});},
  'generate-tts':()=>generate('tts'), 'generate-lab':()=>generate('lab'),
  'lab-mode':async(id)=>{
    S.labRvc=id==='rvc';S.bench=id==='bench';
    if(!S.labRvc)S.ranges=[S.bench?rangeDefaults('threads'):defaultsRange()];
    S.labJob=(S.labRvc?S.lastRvcLab:S.lastTtsLab) || labJobs()[0]?.id || '';
    S.labRank='order';S.compare={};await loadLab();render();
  },
  'add-range':()=>{const available=Object.keys(M(S.lab.model)?.parameters||{}).find((key)=>key!=='seed' && M(S.lab.model).parameters[key].min!=null && !S.ranges.some((r)=>r.parameter===key));
    if(available){S.ranges.push(rangeDefaults(available));render();}},
  'remove-range':(id)=>{S.ranges.splice(Number(id),1);render();},
  'assign-A':(id)=>{S.compare.A=id;refreshResults();}, 'assign-B':(id)=>{S.compare.B=id;refreshResults();},
  'compare-A':()=>{const result=compareAsset('A');if(result)play(result.asset,true);},
  'compare-B':()=>{const result=compareAsset('B');if(result)play(result.asset,true);},
  'open-experiment':openLab,
  'history-filter':(id)=>{S.favorite=id==='favorites';render();},
  'more-results':async()=>{if(S.noMore){toast('Других записей нет');return;}S.resultLimit+=100;await loadResults();refreshResults();},
  'unload-model':async()=>{await api('/models/unload','POST');toast('Модель выгружается');},
  'queue':()=>{S.dock=S.dock==='queue'?'player':'queue';dock();},
  'open-player':()=>{S.dock='player';dock();},
  'cancel-job':async(id)=>{await api('/jobs/'+id+'/cancel','POST');toast('Задача отменена');},
  'job-error':(id)=>modal('Ошибка задачи','<p class="error">'+esc(S.jobs.find((j)=>j.id===id)?.error)+'</p>'),
  'new-project':()=>selectProject(''), 'save-project':()=>saveProject(),
  'delete-project':()=>confirm('Удалить сценарий?','Редактор удалит сценарий. Готовое аудио останется в истории.',async()=>{
    await api('/projects/'+S.script.id,'DELETE');S.projects=await api('/projects');await selectProject('');}),
  'split-script':splitScript,
  'add-line':()=>{if(S.script.lines.length>=96)throw new Error('В сценарии уже 96 реплик.');S.script.selected=S.script.lines.length;S.script.lines.push(newLine());render();},
  'select-line':(id)=>{S.script.selected=Number(id);render();},
  'line-up':(id)=>moveLine(Number(id),-1), 'line-down':(id)=>moveLine(Number(id),1),
  'remove-line':(id)=>{S.script.lines.splice(Number(id),1);S.script.selected=Math.max(0,Math.min(S.script.selected,S.script.lines.length-1));render();},
  'render-script':()=>submitScript(), 'script-line':(id)=>submitScript(Number(id)),
  'script-rvc':(id)=>submitScript(Number(id),true),
  'script-play':(id)=>{const line=S.script.lines[Number(id)],r=resultsById.get(line.result_id);
    play(r?resultAsset(r):{url:'/api/results/'+line.result_id+'/audio/wav',title:line.text,id:line.result_id});},
  'close-dialog':()=>$('#dialog').close(), 'close-toast':(_,element)=>element.closest('.toast')?.remove(),
};
function moveLine(index,delta) {
  const next=index+delta, lines=S.script.lines;
  if (next<0 || next>=lines.length) return;
  [lines[index],lines[next]]=[lines[next],lines[index]];
  S.script.selected=next;render();
}
document.addEventListener('click',async(event)=>{
  const element=event.target.closest('[data-action]');
  if (!element || element.disabled) return;
  const action=element.dataset.action;
  if (action.startsWith('player-')) { player.action(action); return; }
  try {
    await actions[action]?.(element.dataset.id,element);
  } catch(error) { toast(error.message,true); }
});
document.addEventListener('contextmenu',(event)=>{
  const row=event.target.closest('tr');
  const menu=row?.querySelector('[data-action=result-menu]');
  if(menu){event.preventDefault();resultMenu(menu.dataset.id);}
});
document.addEventListener('input',(event)=>{
  const e=event.target;
  if(e.dataset.vd){
    const key=e.dataset.vd;
    if(key==='language'||key==='description'||key==='text')S.design[key]=e.value;
    else if(key==='takes')S.design.takes=Number(e.value);
    else S.design.params[key]=e.value===''?null:Number(e.value);
    if(S.page==='design'){
      const run=$('[data-action=voice-design-run]');
      if(run)run.disabled=!S.design.description.trim()||!S.design.text.trim();
    }
    return;
  }
  changeRvcValue(event);
  if(e.dataset.rvcRange!=null && e.dataset.field!=='parameter' && e.value!=='') S.rvc.lab.ranges[Number(e.dataset.rvcRange)][e.dataset.field]=Number(e.value);
  const cfg=current();
  if(e.dataset.config && cfg && ['text','takes','transcript','similarity'].includes(e.dataset.config)){
    const key=e.dataset.config;cfg[key]=e.type==='checkbox'?e.checked:e.type==='number'?Number(e.value):e.value;
    if(S.page==='tts')draft();
    if(key==='text'){
      if($('#char-count'))$('#char-count').textContent=Array.from(e.value).length+' / 3600';
      const run=$('[data-action=generate-tts],[data-action=generate-lab]');if(run)run.disabled=!(cfg.text.trim()&&cfg.reference_id&&M(cfg.model)?.available);
      const clear=$('[data-action=clear-text]');if(clear)clear.disabled=!e.value;
      scheduleEstimate();
    }
  }
  if(e.dataset.range && cfg){
    cfg.params[e.dataset.range]=Number(e.value);
    const field=$('[data-param="'+e.dataset.range+'"]');if(field)field.value=e.value;
    if(S.page==='tts')draft();
  }
  if(e.dataset.param && cfg){
    const value=e.type==='checkbox'?e.checked:e.value===''?null:Number(e.value);
    if(e.validity.valid && (value!==null || e.dataset.param==='seed')){
      cfg.params[e.dataset.param]=value;
      const slider=$('[data-range="'+e.dataset.param+'"]');if(slider)slider.value=e.value;
      if(S.page==='tts')draft();
      if(e.dataset.param==='threads')scheduleEstimate();
    }
  }
  if(e.dataset.sweep!=null && e.dataset.field!=='parameter') S.ranges[Number(e.dataset.sweep)][e.dataset.field]=Number(e.value);
  if(e.dataset.line!=null && e.dataset.field!=='voice_id'){
    const line=S.script.lines[Number(e.dataset.line)];line[e.dataset.field]=e.type==='number'?Number(e.value):e.value;
  }
  if(e.id==='project-title')S.script.title=e.value;
  if(e.id==='normalize')S.script.normalize=e.checked;
  if(e.id==='fps')S.script.fps=Number(e.value);
  if(e.id==='history-search'){S.search=e.value;refreshResults();}
});
document.addEventListener('change',async(event)=>{
  const e=event.target;
  const cfg=current();
  try{
    if(e.dataset.rvcScope){changeRvcValue(event,true);return;}
    if(e.dataset.coverUpload){await uploadCover(e.dataset.coverUpload,e.files[0]);return;}
    if(e.dataset.coverSource){S.cover[e.dataset.coverSource]=e.value;render();return;}
    if(e.dataset.coverGain){
      const key=e.dataset.coverGain;
      if(e.value!=='' && e.validity.valid)S.cover.mix[key]=Number(e.value);
      else e.value=S.cover.mix[key];
      return;
    }
    if(e.id==='cover-result'){S.cover.result=e.value;refreshResults();return;}
    if(e.dataset.rvcUpload){await uploadRvcAudio(e.dataset.rvcUpload,e.files[0]);return;}
    if(e.dataset.rvcSource){
      const scope=S.rvc[e.dataset.rvcSource];
      scope.source=e.value?{kind:scope.tab,id:e.value,track:'original'}:null;
      render();return;
    }
    if(e.dataset.rvcTrack){S.rvc[e.dataset.rvcTrack].source.track=e.value;return;}
    if(e.dataset.rvcRange!=null && e.dataset.field==='parameter'){
      S.rvc.lab.ranges[Number(e.dataset.rvcRange)]=rvcRangeDefault(e.value);render();return;
    }
    if(e.dataset.rvcChoice){
      const key=e.dataset.rvcChoice;
      S.rvc.lab[key]=[...document.querySelectorAll('[data-rvc-choice="'+key+'"]:checked')].map((node)=>node.value);
      clearUnavailableIndexRange();render();return;
    }
    if(e.id==='rvc-line-mode'){
      current().rvc_mode=e.value;
      if(e.value==='override'&&!current().rvc)current().rvc={...rvcDefaults(firstRvc()),enabled:true};
      if(e.value==='override')rvcConfig('line').enabled=true;
      render();return;
    }
    if(e.id==='rvc-preset' && e.value){
      const preset=S.presets.find((p)=>p.id===e.value);
      if(preset){
        S.rvc.v2v.config=asRvcConfig(preset.config.rvc,firstRvc());
        render();$('#rvc-preset').value=e.value;
      }
      return;
    }
    if(cfg && ['model','language','voice_id','reference_id'].includes(e.dataset.config)){
      const key=e.dataset.config;cfg[key]=e.value;
      if(key==='model'){
        cfg.params=defaults(e.value);prepare(cfg,false);
        if(S.page==='lab')S.ranges=[S.bench?rangeDefaults('threads'):defaultsRange()];
      }
      if(key==='voice_id')cfg.reference_id=V(e.value)?.references[0]?.id || '';
      if(key==='reference_id' || key==='voice_id')cfg.transcript='';
      if(S.page==='tts')draft();S.etat=null;render();
    }
    if(e.dataset.field==='parameter' && e.dataset.sweep!=null){
      S.ranges[Number(e.dataset.sweep)]=rangeDefaults(e.value);render();
    }
    if(e.dataset.line!=null && e.dataset.field==='voice_id'){
      const index=Number(e.dataset.line),line=S.script.lines[index];
      line.voice_id=e.value;line.reference_id=V(e.value)?.references[0]?.id || '';line.transcript='';S.script.selected=index;render();
    }
    if(e.id==='preset-select' && e.value){
      const preset=S.presets.find((p)=>p.id===e.value);
      if(preset){
        const id=e.value;Object.assign(cfg,structuredClone(preset.config));cfg.rvc=asRvcConfig(preset.config.rvc,firstRvc());prepare(cfg);
        if(S.page==='tts')draft();render();$('#preset-select').value=id;
      }
    }
    if(e.id==='projects') await selectProject(e.value);
    if(e.id==='upload') await upload([...e.files]);
    if(e.id==='lab-job') await openLab(e.value);
    if(e.id==='lab-rank'){S.labRank=e.value;refreshResults();}
    if(e.dataset.rate){
      const val=e.value===''?null:Number(e.value);
      const result=await api('/results/'+e.dataset.rate,'PATCH',{rating:val});
      const cached=resultsById.get(result.id);if(cached)cached.rating=result.rating;
      refreshResults();
    }
  }catch(error){toast(error.message,true);}
});
document.addEventListener('dragover',(event)=>{
  const zone=event.target.closest('.dropzone');
  if(zone){event.preventDefault();zone.classList.add('dragover');}
});
document.addEventListener('dragleave',(event)=>event.target.closest('.dropzone')?.classList.remove('dragover'));
document.addEventListener('drop',(event)=>{
  const zone=event.target.closest('.dropzone');
  if(zone){
    event.preventDefault();zone.classList.remove('dragover');
    const files=[...event.dataTransfer.files];
    const request=zone.dataset.coverDrop?uploadCover(zone.dataset.coverDrop,files[0]):
      zone.dataset.rvcDrop?uploadRvcAudio(zone.dataset.rvcDrop,files[0]):upload(files);
    request.catch((e)=>toast(e.message,true));
  }
});
document.addEventListener('toggle',(event)=>{
  if(event.target.matches?.('details.settings:not(.rvc-advanced)'))S.advanced=event.target.open;
  if(event.target.isConnected && event.target.dataset?.rvcFold)S.rvc.folded[event.target.dataset.rvcFold]=event.target.open;
},true);
document.addEventListener('keydown',async(event)=>{
  if(event.target.matches?.('.dropzone') && ['Enter',' '].includes(event.key)){event.preventDefault();event.target.querySelector('input[type=file]')?.click();return;}
  if($('#dialog').open)return;
  if((event.ctrlKey||event.metaKey)&&event.key==='Enter'){
    event.preventDefault();
    try{
      if(S.page==='tts')await generate('tts');
      if(S.page==='lab')await (S.labRvc?runRvc('lab'):generate('lab'));
      if(S.page==='v2v')await runRvc('v2v');
      if(S.page==='cover')await runCover();
      if(S.page==='scripts'&&S.script.lines.length)await submitScript();
    }catch(error){toast(error.message,true);}
  }else if(event.code==='Space'&&!event.target.closest('input,textarea,select,button,a,[contenteditable]')){
    event.preventDefault();player?.action('player-play');
  }
});
window.addEventListener('hashchange',()=>{S.page=Pages[location.hash.slice(1)]?location.hash.slice(1):'tts';$('#workspace').scrollTop=0;render();});
async function snapshot(value) {
  const previous=new Map(S.jobs.map((job)=>[job.id,job]));
  const progressed=value.jobs.some((job)=>job.completed!==(previous.get(job.id)?.completed ?? 0)||
    (['done','failed','cancelled'].includes(job.status)&&previous.get(job.id)?.status!==job.status));
  const modelChanged=S.worker!==value.worker.model || S.rvc.registry.loaded!==value.worker.rvc_model;
  S.rvc.registry.loaded=value.worker.rvc_model;
  S.jobs=value.jobs; S.worker=value.worker.model; S.online=true;
  status();
  if($('#cover-progress'))$('#cover-progress').innerHTML=coverProgress();
  if($('#design-progress'))$('#design-progress').innerHTML=voiceDesignProgress();
  if(S.dock==='queue'&&player)player.node.innerHTML=queueTable();
  if(S.page==='models'&&modelChanged&&!$('#dialog').open)render();
  if(progressed){
    await loadResults();
    if(S.labJob)await loadLab();
    if(S.script.id){await loadProjectJobs();await syncProjectResults();}
    if(S.page==='scripts'&&!$('#workspace').contains(document.activeElement)) render();
    else {
      refreshResults();
      if($('#script-mixes'))$('#script-mixes').innerHTML=scriptMixes();
    }
  }
  if(S.page==='lab'){
    const select=$('#lab-job');
    const jobs=labJobs();
    if(select && [...select.options].map((o)=>o.value).join('|')!==['',...jobs.map((j)=>j.id)].join('|')){
      select.innerHTML=option('','Выберите серию',S.labJob)+jobs.map((j)=>option(j.id,time(j.created)+' · '+j.title.slice(0,26),S.labJob)).join('');
    }
  }
}
function connect() {
  const stream=new EventSource('/api/events');
  let latest=0;
  stream.addEventListener('snapshot',(event)=>{
    latest=Date.now();
    snapshot(JSON.parse(event.data)).catch((error)=>toast(error.message,true));
  });
  stream.addEventListener('heartbeat',()=>{ latest=Date.now(); if(!S.online){S.online=true;status();} });
  const monitor=setInterval(()=>{
    if(latest && Date.now()-latest>5500){S.online=false;status();}
    if(!latest && !navigator.onLine){S.online=false;status();}
  },2000);
  window.addEventListener('pagehide',()=>{stream.close();clearInterval(monitor);},{once:true});
}
async function boot() {
  dock();chrome();
  try{
    S.models=await api('/models');
    await Promise.all([loadLists(),loadResults(),loadRvc(),api('/cover/status').then((status)=>{S.cover.model=status;}).catch(()=>{})]);
    S.jobs=await api('/jobs');S.online=true;
    S.lastTtsLab=S.jobs.find((j)=>['experiment','benchmark'].includes(j.kind))?.id || '';
    S.lastRvcLab=S.jobs.find((j)=>j.kind==='rvc_experiment')?.id || '';
    S.labJob=S.lastTtsLab;
    if(S.labJob)await loadLab();
    render();connect();
  }catch(error){$('#workspace').innerHTML=empty('info','Не удалось подключиться',error.message);toast(error.message,true);}
}
boot();

setInterval(()=>{
  if(S.dock!=='queue')return;
  document.querySelectorAll('[data-elapsed]').forEach((cell)=>{
    const task=S.jobs.find((job)=>job.id===cell.dataset.elapsed);
    if(task?.status==='running'&&task.started)cell.textContent=clock(Date.now()/1000-task.started);
  });
},1000);
