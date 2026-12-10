export function rvcDefaults(model = '') {
  return {
    enabled: false, model_id: model,
    params: { f0up_key: 0, f0method: 'rmvpe', index_rate: 0, protect: .33,
      rms_mix_rate: 1, filter_radius: 3, resample_sr: 0, threads: 4 },
  };
}

export function asRvcConfig(value, model = '') {
  const defaults = rvcDefaults(model);
  if (!value) return defaults;
  return { enabled: value.enabled ?? true, model_id: value.model_id || model,
    params: { ...defaults.params, ...value.params } };
}

export function rvcUi({ esc, icon, input, option, button, textButton, empty, mon, disabled }) {
  const methods = { rmvpe:'RMVPE', pm:'Praat (PM)', harvest:'Harvest', crepe:'CREPE' };

  function controls(scope, config, registry, showToggle = true) {
    const { models, available } = registry;
    if (!available || !models.some((m)=>m.compatible)) {
      return `<p class="note">${esc(!available ? registry.error || 'Окружение RVC недоступно.' : 'Импортируйте проверенную модель в разделе «Модели».')}</p>
        ${textButton('cpu','Открыть модели','go-models','','ghost')}`;
    }
    const model = models.find((m)=>m.id===config.model_id);
    const p = config.params;
    const prefix = 'data-rvc-scope="' + scope + '"';
    const index = model?.has_index && model.compatible;
    const pitch = model?.meta?.f0 !== false;
    const parameter = (name,label,min,max,step,help,blocked=false,value=p[name]) =>
      `<label class="paramrow two" title="${esc(help)}"><span class="field-title">${label}</span>
        <input aria-label="${label}" type="number" min="${min}" max="${max}" step="${step}" ${prefix} data-rvc-param="${name}" value="${esc(value)}" ${disabled(blocked)}></label>`;
    const select = (name, label, options, help, blocked=false) => input(label,`<select aria-label="${label}" ${prefix} data-rvc-param="${name}" ${disabled(blocked)}>
       ${options.map(([id,text])=>option(id,text,p[name])).join('')}</select>`,help);
    return `
      ${showToggle ? `<label class="paramrow check"><span class="field-title">Включить RVC</span>
        <input type="checkbox" ${prefix} data-rvc-config="enabled" ${config.enabled?'checked':''}></label>` : ''}
      ${(!showToggle || config.enabled) ? `
        ${input('Модель RVC',`<select aria-label="Модель RVC" ${prefix} data-rvc-config="model_id">${option('','Выберите модель',config.model_id)}
          ${models.filter((m)=>m.compatible).map((m)=>option(m.id,m.name,config.model_id)).join('')}</select>`)}
        ${parameter('f0up_key','Pitch Shift, пт',-24,24,1,'Сдвиг высоты основного тона в полутонах.',!pitch,pitch?p.f0up_key:0)}
        ${select('f0method','Метод F0',registry.methods.map((m)=>[m,methods[m] || m]),'Способ оценки основного тона входной речи.',!pitch)}
        ${parameter('index_rate','Index Rate',0,1,.01,index?'Вес поиска по индексу целевого голоса.':'У модели нет .index. Для неё значение автоматически равно 0.',!index,index?p.index_rate:0)}
        ${!index ? '<p class="note rvc-index-note">Индекс отсутствует · Index Rate 0</p>' : ''}
        ${parameter('protect','Protect',0,.5,.01,'Защита неголосовых согласных и дыхания. 0 — максимальная защита, 0,5 — выключена.',!pitch)}
        <details class="settings rvc-advanced"><summary>Дополнительные параметры RVC</summary>
          ${parameter('rms_mix_rate','RMS Mix Rate',0,1,.01,'0 сохраняет огибающую входа. 1 использует громкость результата.')}
          ${select('filter_radius','Фильтр Harvest',[[0,'Выключен'],[3,'Медианный · 3']], 'Медианный фильтр F0. Действует только с Harvest.', p.f0method!=='harvest'||!pitch)}
          ${select('resample_sr','Частота экспорта',[[0,'Как у модели'],[16000,'16 кГц'],[24000,'24 кГц'],[32000,'32 кГц'],[40000,'40 кГц'],[44100,'44,1 кГц'],[48000,'48 кГц']], 'Изменяет частоту итогового WAV.')}
          ${parameter('threads','CPU-потоки',1,registry.threads,1,'Число потоков PyTorch в процессе RVC.')}
        </details>` : ''}
    `;
  }

  function panel(scope, config, registry, opened, toggle = true, title = 'Преобразование голоса (RVC)') {
    const model = registry.models.find((m)=>m.id===config.model_id);
    return `<details class="ins-section rvc-section" data-rvc-fold="${scope}" ${opened?'open':''}>
      <summary><span>${icon('activity',14)} ${esc(title)}</span>${toggle&&config.enabled&&model ? `<small class="mono">${esc(model.name)}</small>` : ''}</summary>
      <div class="rvc-controls">${controls(scope,config,registry,toggle)}</div>
    </details>`;
  }

  function sources(scope, picker, uploads, voices, recordings) {
    const { tab, source } = picker;
    const list = tab==='upload' ? uploads.map((item)=>[item.id,item.name]) :
      tab==='reference' ? voices.flatMap((voice)=>voice.references.map((r)=>[r.id,voice.name+' / '+r.name])) :
      recordings.map((r)=>[r.id,r.config.text.slice(0,95)]);
    const picked = source?.kind===tab ? source.id : '';
    return `<section class="rvc-source">
      <div class="row"><h2 class="section-title">${icon('file')} Исходная дорожка</h2><span class="spacer"></span>
      <div class="segmented">${[['upload','Файл'],['reference','Библиотека'],['result','История']].map(([key,title])=>
        `<button type="button" data-action="rvc-source-tab" data-id="${scope}:${key}" aria-pressed="${tab===key}">${title}</button>`).join('')}</div></div>
      ${tab==='upload' ? `<label class="dropzone rvc-dropzone" tabindex="0" data-rvc-drop="${scope}">${icon('upload',19)}<b>Перетащите аудио или выберите файл</b>
        <span>WAV, MP3, OGG, FLAC и другие форматы FFmpeg</span>
        <input type="file" data-rvc-upload="${scope}" accept="audio/*,.ogg,.opus,.m4a,.flac,.webm,.aac,.aiff" hidden></label>` : ''}
      <div class="row rvc-input-row">
        <select data-rvc-source="${scope}" aria-label="Выберите исходную дорожку" ${disabled(!list.length)}>
          ${option('','Выберите аудио',picked)}${list.map(([id,title])=>option(id,title,picked)).join('')}
        </select>
        ${tab==='result' && picked ? `<select data-rvc-track="${scope}" aria-label="Дорожка результата">${option('original','Исходный дубль',source.track)}${option('output','Готовая дорожка',source.track)}</select>` : ''}
        ${button('play','Прослушать исходную дорожку','rvc-play-source',scope,!picked)}
      </div>
    </section>`;
  }

  function models(registry) {
    return `<div class="row"><h2>Голосовые модели RVC</h2><span class="spacer"></span>${textButton('upload','Импорт .pth или ZIP','rvc-import','','primary',!registry.available)}</div>
      <p class="note">${esc(registry.available?'Модели проверяются при импорте. Индекс можно добавить к зарегистрированной модели.':registry.error)}</p>
      ${registry.models.length ? `<div class="table-box model-table"><table><thead><tr><th>Название / источник</th><th>Версия</th><th>КГц</th><th>Размер весов</th><th>Индекс</th><th>Проверка</th><th>Состояние</th><th></th></tr></thead><tbody>
      ${registry.models.map((m)=>`<tr><td><strong>${esc(m.name)}</strong>${m.source?`<br><small>${esc(m.source)}</small>`:''}</td><td class="mono">${esc(m.meta.version || '—')}</td>
      <td class="mono">${m.meta.sample_rate?m.meta.sample_rate/1000:'—'}</td><td class="mono">${mon(m.meta.bytes/(1024*1024),1)} МиБ</td>
      <td>${m.has_index?'Есть':'—'}</td><td class="${m.compatible?'status-done':'error'}" title="${esc(m.meta.error||'Совместимые веса · weights_only')}">${m.compatible?'Пройдена':'Ошибка'}</td>
      <td>${registry.loaded===m.id?'В памяти':'На диске'}</td><td class="actions">
      ${button('file','Пути и сведения о модели','rvc-model-info',m.id)}
      ${button('plus','Добавить или заменить индекс .index','rvc-index',m.id,!m.compatible)}</td></tr>`).join('')}</tbody></table></div>` :
        empty('cpu','Моделей RVC пока нет','Импортируйте .pth или ZIP.')}`;
  }
  return { controls, panel, sources, models, methods };
}
