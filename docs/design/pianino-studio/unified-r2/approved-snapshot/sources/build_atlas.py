from pathlib import Path
import json, base64, hashlib, shutil, html, collections

WORK=Path(__file__).resolve().parent
BASE=WORK.parent
OUT=BASE/'concept-r2-deliverables'
OUT.mkdir(exist_ok=True)
(OUT/'images').mkdir(exist_ok=True)
(OUT/'sources').mkdir(exist_ok=True)
(OUT/'evidence').mkdir(exist_ok=True)

IMAGE_MAP={
 '01-studio.png':'exec-74e8b52b-e84b-43da-a193-3d60960cac5d.png',
 '02-learning.png':'exec-186ebc68-cc07-4e28-976c-75b17518c970.png',
 '03-assist.png':'exec-56d8ddf4-d7d2-4961-9f6b-88dcd167b35c.png',
 '04-setup.png':'exec-e0d96476-0100-4b91-9386-58f6cabb5784.png',
}
for dest,src in IMAGE_MAP.items():
    shutil.copyfile(BASE/'generated_images'/src,OUT/'images'/dest)

NAV=['Студия','Обучение','Каталог MIDI','Каталог нот','Импорт','Аудио → MIDI','Настройки','Помощь']
data=[]
for name in ['root-screens.json','library-catalog-screens.json','editor-practice-screens.json']:
    data.extend(json.loads((WORK/name).read_text()))
ids={s['id'] for s in data}
assert len(ids)==len(data)
controls=[]
for s in data:
    s.setdefault('fields',[]);s.setdefault('actions',[]);s.setdefault('states',[]);s.setdefault('rules',[]);s.setdefault('sources',[])
    if s['section']=='Играть самому':s['section']='Обучение'
    for i,f in enumerate(s['fields'],1):
        f['id']=f"{s['id']}.F{i:03}"
        controls.append(dict(id=f['id'],screen=s['id'],screen_title=s['title'],section=s['section'],role='Поле',label=f['label'],value=f.get('value',''),effect='Отображение или настройка указанного параметра; применение только явно по правилам экрана.',options=f.get('options',[]),path=s['path']))
    seq=[0]
    def walk(actions,parents=[]):
        for a in actions:
            seq[0]+=1;a['id']=f"{s['id']}.A{seq[0]:03}"
            a.setdefault('kind','secondary');a.setdefault('when','В соответствующем контексте');a.setdefault('confirm',False)
            if a.get('target') and a['target'] not in ids:raise ValueError((s['id'],a['label'],a['target']))
            controls.append(dict(id=a['id'],screen=s['id'],screen_title=s['title'],section=s['section'],role='Подменю' if a.get('items') else 'Действие',label=a['label'],effect=a.get('effect',''),when=a['when'],target=a.get('target'),confirm=a['confirm'],path=' → '.join([s['path']]+parents+[a['label']])))
            walk(a.get('items',[]),parents+[a['label']])
    walk(s['actions'])
    s['sources']=[p.replace('Pianino-Autoplay/','',1) if p.startswith('Pianino-Autoplay/') else p for p in s['sources']]

data.sort(key=lambda s:((NAV+['Общие']).index(s['section']) if s['section'] in NAV+['Общие'] else 99,s['id']))
shortcuts=json.loads((WORK/'shortcut-actions.json').read_text())
library_actions=json.loads((WORK/'library-actions.json').read_text())
metadata={
 'title':'Pianino Studio — объединённый концепт R2',
 'date':'2026-12-26','timezone':'Europe/Moscow','revision':'R2','status':'На согласовании — не утверждён',
 'source_commit':'7aa6df9a2e019d92c2da4829b996759d257d6737',
 'purpose':'Согласовать внешний вид, адреса всех меню и поведение кнопок до изменения дизайна приложения.',
 'latest_user_correction':'Полуавтоматический режим на основе анализа игры пользователя и обучение должны быть видны с главной. R1 слишком повторял старый дизайн.',
 'rejected':['Три первоначальные иллюстрации R1 (старая компоновка, настройка акапеллы, настройки клавиш). Они не входят в эталон R2.'],
 'scope_note':'Это атлас концепта, не исполняемая сборка Pianino. В файле работает просмотр экранов, схем, меню и описаний; звук, ввод в игру и распознавание не запускаются.',
 'navigation':NAV,
 'screen_count':len(data),'control_occurrences':len(controls),'registered_shortcuts':73,'legacy_library_commands':41,
 'count_note':'Экраны включают подэкраны, панели, меню и состояния. Число элементов — контекстные позиции, включая повторяющиеся Сохранить/Назад/Пауза; это не число новых функций и не число одновременно видимых кнопок.',
 'approval':{'approved':False,'approval_message':None,'approved_at':None,'repository_write':'Только после явного утверждения R2 или следующей исправленной редакции пользователем.'},
 'visual_policy':'Крупные изображения показывают художественное направление. Точные названия, ограничения, состояния и действия фиксирует реестр. При противоречии до реализации исправляются и рисунок, и реестр; нельзя выбирать удобный вариант молча.',
 'target_path':'docs/design/pianino-studio/unified-r2/',
}
decisions=[
 ('D01','Каркас','Общая шапка и рабочая область Rust, узкая подписанная навигация, большая клавиатура и плотный список. У старой версии сохраняются понятные адреса команд, а не её целая компоновка.'),
 ('D02','Три режима','Автоматически / Полуавтоматически / Вручную видны на главной. Место исполнения выбирается отдельно: ПК или игра.'),
 ('D03','Персональная помощь','Полуавтоматический режим показывает измеренный профиль, фиксированную или адаптивную помощь, вашу партию и сопровождение. Не подменяется ручной подсказкой аккордов.'),
 ('D04','Обучение','Второй пункт навигации. Путь: оценка уровня → упражнение → разбор ошибок → повтор. Вход «Учить фрагмент» находится у выделения на партитуре.'),
 ('D05','Библиотека','Плотный список справа; двойной щелчок открывает без запуска. Все операции сохраняются в доступной полной библиотеке. Очередь прослушивания, загрузки и распознавания разделены.'),
 ('D06','Игра и вокал','Четыре сочетания авто/ручной × с/без акапеллы. Голос до посадки: down → 1000 мс → E down/up → отдельное ожидание посадки → синхронный старт.'),
 ('D07','Клавиши','На кнопках — назначения активного профиля. Обычный Studio F2/F3/F4 и P09 с левым Alt F2/F3/F6 не смешиваются. Буквы/цифры для голоса запрещены.'),
 ('D08','Пространство','Значимое расширение состава постоянных элементов относительно §11.4 вынесено на это согласование: видимые три режима и контекст персональной помощи. До утверждения правило ТЗ не считается изменённым.'),
 ('D09','Источник и правки','Оригинал, адаптация, черновик и сохранённая версия различимы. −1 октава не суммируется скрыто повторно; экспорт исходника отдельный.'),
 ('D10','Статус готовности','Концепт не закрывает функциональные/физические проверки. Связь измеренного Skill с общим персональным игровым полуавтоматом C4 требует завершения и проверки.'),
]
states_global=[
 ('Нет композиции','Открыть файл / каталог / новая партия; транспорт неактивен с причиной.'),
 ('Нет профиля','Оценить уровень или выбрать фиксированную сложность; не рисовать вымышленный персональный результат.'),
 ('Анализ профиля','Показать этап и отмену; прежний профиль остаётся до явного применения.'),
 ('Полуавтомат активен','Видны ваша партия, сопровождение, текущая сложность и граница будущего изменения.'),
 ('Ожидание ноты/аккорда','Отличается от паузы; показывает принятые и недостающие клавиши.'),
 ('Пауза','Позиция неподвижна; собственное голосовое удержание сохраняется только в соответствующем вокальном режиме.'),
 ('Не выбран процесс','Объяснение рядом со стартом и кнопка выбора окна.'),
 ('Не готов звук','Назван конкретный отсутствующий выход, тест или файл; нет фиктивного «Готово».'),
 ('Несохранённый черновик','Явно назвать проект/текст/MP3-привязку/профиль, который изменён.'),
 ('Фокус потерян','Игровой ввод приостановлен; возврат не запускает сеанс автоматически.'),
 ('Отмена / ошибка / частичный результат','Отдельные состояния с сохранённым результатом и понятным продолжением.'),
 ('Завершено','Итог, разбор и повтор. Повтор — новое явное действие.'),
]
doc={'meta':metadata,'decisions':[{'id':i,'title':t,'decision':d} for i,t,d in decisions], 'global_states':[{'name':a,'rule':b} for a,b in states_global], 'screens':data,'controls':controls,'shortcuts':shortcuts,'library_actions':library_actions}

payload=json.dumps(doc,ensure_ascii=False,indent=2)
(OUT/'Pianino_Studio_UI_Concept_R2_Controls.json').write_text(payload,encoding='utf-8')

font=BASE/'Pianino-Autoplay/Release3180/Overlay/files/Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180/Manrope-Regular.ttf'
font64=base64.b64encode(font.read_bytes()).decode()
images={p.name:'data:image/png;base64,'+base64.b64encode(p.read_bytes()).decode() for p in sorted((OUT/'images').glob('*.png'))}

HTML=r'''<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Pianino Studio · Концепт R2</title>
<style>
@font-face{font-family:Manrope;src:url(data:font/ttf;base64,__FONT__) format('truetype');font-display:swap}
:root{--bg:#090a17;--surface:#101329;--surface2:#181b35;--line:#363854;--text:#f4f5ff;--muted:#abb2cf;--cyan:#53efdc;--purple:#ba91f6;--amber:#ffd075;--red:#ff909f}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:15px/1.6 Manrope,Arial,sans-serif}button,input,select{font:inherit}button,a{touch-action:manipulation}button{cursor:pointer;color:var(--text);background:#1a2037;border:1px solid var(--line);border-radius:9px;padding:9px 13px}button:hover{border-color:var(--cyan);background:#213044}button:focus-visible,a:focus-visible,input:focus-visible,summary:focus-visible{outline:3px solid var(--cyan);outline-offset:3px}button.primary{background:var(--cyan);border-color:var(--cyan);color:#05171e;font-weight:800}button.danger{border-color:#8a485b;color:var(--red)}button.active{background:#2b2950;border-color:var(--purple);color:#fff}a{color:var(--cyan)}input,select{color:var(--text);border:1px solid var(--line);background:#0b1023;border-radius:8px;padding:9px 11px;min-width:0}input{width:100%}.top{position:sticky;top:0;z-index:30;background:#0c1020f5;border-bottom:1px solid var(--line);display:flex;align-items:center;gap:14px;padding:12px 22px;backdrop-filter:blur(10px)}.brand{font-size:19px;font-weight:800;white-space:nowrap}.badge{padding:3px 9px;border:1px solid #6f548d;color:#dac5ff;border-radius:20px;font-size:11px;letter-spacing:.03em}.spacer{flex:1}.topnav{display:flex;gap:7px}.topnav button{font-size:12px}.shell{display:grid;grid-template-columns:260px minmax(0,1fr)}.sidebar{position:sticky;top:70px;height:calc(100vh - 70px);overflow:auto;padding:18px 14px;border-right:1px solid var(--line);background:#0b0e1c}.sidebar label{font-size:12px;color:var(--muted)}.sidebar input{margin:6px 0 15px}.group{padding:12px 7px 5px;color:var(--muted);font-size:11px;text-transform:uppercase;letter-spacing:.08em}.screenlink{display:block;text-align:left;width:100%;font-size:12px;border:0;background:transparent;border-radius:7px;padding:8px;margin:2px 0}.screenlink span{display:inline-block;width:31px;color:var(--muted);font-size:10px}.screenlink.active{background:#282944;color:#fff;border-left:3px solid var(--cyan)}main{padding:25px 30px 70px;min-width:0;max-width:1800px}.crumb{font-size:12px;color:var(--muted);margin-bottom:8px}.titleline{display:flex;align-items:flex-start;gap:15px}h1{font-size:29px;line-height:1.3;margin:3px 0 10px;font-weight:800}h2{font-size:21px;margin:24px 0 12px}h3{font-size:16px;margin:18px 0 8px}p{margin:8px 0 15px}.lead{color:#d1d6e9;max-width:1050px}.context{padding:12px 16px;background:#191931;border-left:3px solid var(--purple);font-size:13px;color:#d6c9f2;margin:14px 0 19px}.tabs{display:flex;gap:7px;flex-wrap:wrap;border-bottom:1px solid var(--line);padding:0 0 12px;margin:17px 0}.tabs button{font-size:13px}.hero{display:block;width:100%;height:auto;border:1px solid var(--line);border-radius:10px}.caption{font-size:12px;color:var(--muted);margin:9px 0 20px}.two{display:grid;grid-template-columns:1fr 1fr;gap:18px}.panel{border:1px solid var(--line);border-radius:10px;background:#101528;padding:17px;margin:14px 0}.panel h3{margin-top:0}.rows{margin:0;padding:0;list-style:none}.rows li{padding:11px 0;border-bottom:1px solid #252d44}.rows li:last-child{border-bottom:0}.tag{display:inline-block;font-size:10px;padding:2px 7px;border-radius:10px;background:#233644;color:#b6fff2;margin:0 4px}.muted{color:var(--muted)}.small{font-size:12px}.mono{font-family:ui-monospace,Consolas,monospace;color:var(--purple);font-size:11px}.sectionlink{color:var(--cyan);background:transparent;border:0;padding:2px 0;text-align:left}.rule{padding:10px 0;border-bottom:1px solid #20283c;font-size:13px}.rule:last-child{border:0}.stateline{padding:12px 15px;margin:10px 0;border:1px solid var(--line);border-left:3px solid var(--purple);border-radius:7px}.stateline strong{display:block;color:#e9d5ff;margin-bottom:4px}.stateline .next{font-size:12px;color:var(--cyan);margin-top:5px}table{width:100%;border-collapse:collapse;font-size:12px}th{text-align:left;color:var(--muted);font-weight:600;position:sticky;top:71px;background:#101528;padding:11px 10px;border-bottom:1px solid #41445f}td{padding:12px 10px;border-bottom:1px solid #262d44;vertical-align:top}td:first-child{white-space:nowrap}.tablewrap{overflow:auto;border:1px solid var(--line);border-radius:9px;margin:14px 0}.buttonlabel{border:0;background:transparent;text-align:left;color:var(--cyan);padding:0}.buttons{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0}.menu{border:1px solid var(--line);border-radius:8px;background:#14172b;margin:8px 0}.menu summary{cursor:pointer;padding:10px 13px;color:#e1d3fa;list-style-position:inside}.menu .menuinner{padding:0 14px 12px 24px}.menuitem{padding:9px 0;border-top:1px solid #2c3147}.menuitem p{font-size:12px;color:var(--muted);margin:4px 0}.menu .menu{margin-left:7px}.blueprint{border:1px solid #4d4265;background:#0d0b20;border-radius:12px;overflow:hidden;margin-top:17px}.bphead{background:#14142b;padding:12px 18px;border-bottom:1px solid #3d3c57;display:flex;justify-content:space-between;font-size:13px}.bpbody{display:grid;grid-template-columns:145px minmax(0,1fr)}.bpnav{border-right:1px solid #34334d;padding:18px 10px;background:#0b0d1d}.bpnav div{padding:9px 7px;font-size:11px;color:#adb4d0}.bpnav div.sel{color:var(--cyan);border-left:2px solid var(--cyan);background:#172139}.bpmain{padding:21px;min-width:0}.bpmain h2{margin:0 0 7px;font-size:20px}.bpfields{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:16px;padding:18px 0}.bpfield{min-width:0}.bpfield label{display:block;color:#c1cae4;font-size:12px;margin:0 0 5px}.bpvalue{min-height:38px;padding:8px 11px;border:1px solid #393b5c;border-radius:7px;background:#11172d;font-size:12px;word-break:break-word}.bpvalue.info{background:transparent;border:0;padding:3px 0;color:#e5defb}.bpvalue select{width:100%;font-size:12px;padding:0;border:0;background:transparent;pointer-events:none}.bpfoot{border-top:1px solid #37384e;padding-top:13px;margin-top:8px}.note{font-size:11px;color:#a9b1cb}.flow{display:flex;gap:10px;flex-wrap:wrap;margin:15px 0}.flow button{flex:1;min-width:130px;border-color:#7a5c9e}.all-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:13px}.overview-item{background:#11162a;border:1px solid var(--line);border-radius:9px;padding:17px}.overview-item h3{margin-top:0}.screen-count{color:var(--muted);font-size:12px}.hidden{display:none!important}.callout{padding:15px 18px;background:#102b32;border:1px solid #35656b;border-radius:9px}.warning{background:#2a2317;border-color:#665735;color:#ffdfaa}.drawernav{display:none}.decision{border-top:1px solid var(--line);padding:13px 0}.decision strong{color:var(--cyan)}dialog{background:#10172c;color:var(--text);border:1px solid #6a5b87;border-radius:14px;padding:24px;width:min(740px,94vw);max-height:85vh;overflow:auto}dialog::backdrop{background:#000a;backdrop-filter:blur(3px)}dialog h2{margin:4px 0 12px}.dialogclose{float:right;padding:6px 10px}.legend{display:flex;gap:20px;flex-wrap:wrap;font-size:12px}.cyan{color:var(--cyan)}.purple{color:var(--purple)}.sourcedetails{font-size:11px;color:var(--muted);word-break:break-word}.noresult{padding:30px;color:var(--muted)}.footer{font-size:11px;color:var(--muted);border-top:1px solid var(--line);padding:18px 0;margin-top:35px}.wide.shell{grid-template-columns:1fr}.wide .sidebar{display:none}
@media(max-width:1150px){main{padding:21px 20px}.shell{grid-template-columns:220px minmax(0,1fr)}.sidebar{padding:14px 10px}.top{padding:10px 15px;gap:9px}.brand{font-size:16px}.topnav button{padding:7px 9px;font-size:11px}.badge{font-size:10px}h1{font-size:25px}.bpbody{grid-template-columns:115px minmax(0,1fr)}}
@media(max-width:820px){.shell{grid-template-columns:1fr}.sidebar{position:fixed;left:0;top:61px;width:280px;z-index:25;box-shadow:10px 0 30px #0008;display:none}.sidebar.open{display:block}.top .badge{display:none}.brand{font-size:14px}.topnav{gap:4px}.topnav button{font-size:10px;padding:6px}.two,.all-grid{grid-template-columns:1fr}.bpbody{grid-template-columns:1fr}.bpnav{display:none}.bpfields{grid-template-columns:1fr}.bpmain{padding:15px}.top{flex-wrap:wrap}.titleline{display:block}main{padding:18px 12px}.hero{border-radius:6px}.tablewrap{font-size:11px}}
@media print{.top,.sidebar,.tabs,.noprint{display:none!important}.shell{display:block}body{background:white;color:#111}main{padding:0;max-width:none}.panel,.blueprint,.overview-item{break-inside:avoid;background:white;color:#111}.hero{max-height:220mm;object-fit:contain}th{position:static;background:#eee;color:#222}td{color:#111}.muted,.caption,.lead{color:#444}button{color:#111}a{color:#146b69}h1,h2{break-after:avoid}}
</style></head><body>
<header class="top"><button id="navToggle" aria-label="Показать оглавление">☰</button><div class="brand">Pianino Studio <span class="cyan">R2</span></div><span class="badge">КОНЦЕПТ · НА СОГЛАСОВАНИИ</span><div class="spacer"></div><nav class="topnav"><button data-view="screen" data-screen="S01">Главная</button><button data-view="screen" data-screen="P01">Обучение</button><button data-view="overview">Все экраны</button><button data-view="registry">Реестр</button><button data-view="decisions">Что согласуем</button></nav></header>
<div class="shell" id="shell"><aside class="sidebar" id="sidebar"><label for="screenSearch">Найти экран, меню или кнопку</label><input id="screenSearch" placeholder="Полуавтомат, MP3, октава…"><div id="screenLinks"></div></aside><main id="content"></main></div>
<dialog id="actionDialog"><button class="dialogclose" aria-label="Закрыть">Закрыть</button><div id="actionInfo"></div></dialog>
<script id="concept-data" type="application/json">__DATA__</script><script id="concept-images" type="application/json">__IMAGES__</script>
<script>
const D=JSON.parse(document.getElementById('concept-data').textContent),IMG=JSON.parse(document.getElementById('concept-images').textContent),BY=Object.fromEntries(D.screens.map(s=>[s.id,s]));
const C=document.getElementById('content'),dialog=document.getElementById('actionDialog');let current='S01',tab='visual',mode='screen';
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const norm=s=>String(s??'').toLowerCase().replaceAll('ё','е');
const grouped={};D.screens.forEach(s=>(grouped[s.section]??=[]).push(s));
const imageFor={S01:'01-studio.png',P01:'02-learning.png',P02:'03-assist.png',P03:'02-learning.png',G02:'04-setup.png',C01:'05-catalog.png',U02:'06-settings.png',P04:'07-analysis.png'};
function nav(q=''){document.getElementById('screenLinks').innerHTML=Object.entries(grouped).map(([g,ss])=>{const filtered=ss.filter(s=>norm(JSON.stringify(s)).includes(norm(q)));return !filtered.length?'':`<div class="group">${esc(g)}</div>${filtered.map(s=>`<button class="screenlink ${current===s.id?'active':''}" data-screen="${s.id}"><span>${s.id}</span>${esc(s.title)}</button>`).join('')}`}).join('');}
function link(id,label){return `<button class="sectionlink" data-screen="${esc(id)}">${esc(label??BY[id]?.title??id)} →</button>`;}
function flat(actions){return actions.flatMap(a=>[a,...flat(a.items??[])]);}
function btn(a){return `<button class="${a.kind==='primary'?'primary':a.kind==='danger'?'danger':''}" data-action="${a.id}" title="Показать действие и условия">${esc(a.label)}</button>`;}
function menu(a){if(!a.items?.length)return `<div class="menuitem"><button class="buttonlabel" data-action="${a.id}">${esc(a.label)}</button><span class="mono"> ${a.id}</span><p>${esc(a.effect)}</p>${a.target?link(a.target):''}</div>`;return `<details class="menu"><summary>${esc(a.label)} <span class="mono">${a.id}</span></summary><div class="menuinner">${a.items.map(menu).join('')}</div></details>`;}
function wire(s){const fields=s.fields.map(f=>`<div class="bpfield"><label>${esc(f.label)} <span class="mono">${f.id}</span></label><div class="bpvalue ${f.type==='info'?'info':''}">${esc(f.value??'')}${f.options?.length?`<div class="note">${f.options.map(esc).join(' · ')}</div>`:''}</div></div>`).join('');const menus=s.actions.filter(a=>a.items?.length),buttons=s.actions.filter(a=>!a.items?.length);return `<div class="blueprint"><div class="bphead"><b>Pianino Studio</b><span class="note">СХЕМА ЭКРАНА ${s.id} · КОНЦЕПТ</span></div><div class="bpbody"><div class="bpnav">${D.meta.navigation.map(n=>`<div class="${n===s.section?'sel':''}">${esc(n)}</div>`).join('')}</div><div class="bpmain"><h2>${esc(s.title)}</h2><div class="note">${esc(s.purpose)}</div><div class="bpfields">${fields||'<div class="note">На этой поверхности основное содержимое — команды и состояния.</div>'}</div>${menus.map(menu).join('')}<div class="bpfoot"><div class="buttons">${buttons.map(btn).join('')}</div><div class="note">Нажатие в атласе показывает назначение кнопки. Приложение и игровой ввод здесь не запускаются.</div></div></div></div></div>`;}
function actionTable(s){return `<div class="tablewrap"><table><thead><tr><th>ID</th><th>Кнопка / пункт</th><th>Действие и условие</th><th>Переход</th></tr></thead><tbody>${flat(s.actions).map(a=>`<tr><td class="mono">${a.id}</td><td><button class="buttonlabel" data-action="${a.id}">${esc(a.label)}</button>${a.items?.length?' <span class="tag">Меню</span>':''}${a.confirm?' <span class="tag">Подтверждение</span>':''}</td><td>${esc(a.effect)}<div class="muted small">${esc(a.when??'')}</div></td><td>${a.target?link(a.target):'В текущем контексте'}</td></tr>`).join('')}</tbody></table></div><h3>Поля и переключатели</h3><div class="tablewrap"><table><thead><tr><th>ID</th><th>Поле</th><th>Значение / варианты</th></tr></thead><tbody>${s.fields.map(f=>`<tr><td class="mono">${f.id}</td><td>${esc(f.label)}</td><td>${esc(f.value)}${f.options?.length?`<div class="muted">${f.options.map(esc).join(' · ')}</div>`:''}</td></tr>`).join('')}</tbody></table></div>`;}
function states(s){return s.states.map(st=>`<div class="stateline"><strong>${esc(st.name)}</strong>${esc(st.message)}<div class="next">Следующий шаг: ${esc(st.next)}</div></div>`).join('')||'<div class="panel">Для этой поверхности действуют общие состояния выбранного документа и текущей задачи.</div>';}
function render(){const s=BY[current];nav(document.getElementById('screenSearch').value);const src=IMG[imageFor[current]];let body='';if(tab==='visual')body=(src?`<img class="hero" src="${src}" alt="Визуальный концепт ${esc(s.title)}"><div class="caption">R2 · иллюстрация целевого интерфейса. Пример композиции и результатов. Точные действия и состояния — во вкладках ниже.</div>`:`<div class="context">Для этого подэкрана приведён точный состав и схема размещения элементов в общей оболочке R2. Художественный образец оболочки — главная и обучение.</div>${wire(s)}`)+`<div class="two"><div class="panel"><h3>Назначение и переходы</h3><p>${esc(s.purpose)}</p>${s.actions.filter(a=>a.target).slice(0,8).map(a=>`<div>${link(a.target,a.label)}</div>`).join('')}</div><div class="panel"><h3>Что нельзя потерять</h3>${s.rules.slice(0,5).map(x=>`<div class="rule">${esc(x)}</div>`).join('')}</div></div>`;if(tab==='scheme')body=wire(s);if(tab==='controls')body=actionTable(s)+`<h3>Раскрываемые меню</h3>${s.actions.filter(a=>a.items?.length).map(menu).join('')||'<p class="muted">Отдельных вложенных меню нет.</p>'}`;if(tab==='states')body=states(s)+`<h3>Правила поведения</h3>${s.rules.map(x=>`<div class="rule">${esc(x)}</div>`).join('')}`;C.innerHTML=`<div class="crumb">${esc(s.path)}</div><div class="titleline"><h1>${esc(s.title)}</h1><span class="badge">${s.id}</span></div><p class="lead">${esc(s.purpose)}</p><div class="tabs">${[['visual','Макет'],['scheme','Схема экрана'],['controls','Кнопки и подменю'],['states','Состояния и правила']].map(([a,b])=>`<button data-tab="${a}" class="${tab===a?'active':''}">${b}</button>`).join('')}</div>${body}<details class="panel sourcedetails"><summary>Основания: текущий код и согласованные требования</summary><p>Исходная сборка: ${D.meta.source_commit}. Новый вид пока не утверждён и не реализован.</p>${s.sources.map(x=>`<div>${esc(x)}</div>`).join('')}</details><div class="footer">${D.meta.title} · ${D.meta.date} · ${D.meta.status}. Полный реестр включает ${D.meta.screen_count} экранов/панелей и их контекстные элементы. Это не число одновременно видимых кнопок.</div>`;mode='screen';}
function go(id){if(!BY[id])return;current=id;tab='visual';history.replaceState(null,'','#'+id);render();document.getElementById('sidebar').classList.remove('open');window.scrollTo(0,0);}
function overview(){mode='overview';C.innerHTML=`<div class="crumb">Объединённый концепт · R2</div><h1>Все разделы, меню и подэкраны</h1><p class="lead">На главной остаются восемь понятных разделов. Внутри сохранены полная библиотека, редактирование, обучение, акапелла, каталоги и обслуживание приложения.</p><div class="callout">${D.meta.screen_count} экранов и панелей · 73 назначаемые команды · 41 исходная команда библиотеки. Повторы «Назад», «Сохранить», «Пауза» относятся к разным контекстам; это не расширение главного экрана сотнями кнопок.</div><div class="all-grid">${Object.entries(grouped).map(([g,ss])=>`<section class="overview-item"><h3>${esc(g)}</h3>${ss.map(s=>`<div class="rule"><span class="mono">${s.id}</span> ${link(s.id,s.title)}</div>`).join('')}</section>`).join('')}</div>`;window.scrollTo(0,0);}
function registry(q=''){mode='registry';const found=D.controls.filter(c=>norm([c.label,c.path,c.effect,c.id].join(' ')).includes(norm(q)));C.innerHTML=`<div class="crumb">Контекстный реестр элементов</div><h1>Все кнопки, поля и подменю</h1><p class="lead">У каждого элемента есть постоянный ID и объяснение действия. Поиск работает по названиям, путям и описаниям.</p><input id="registrySearch" value="${esc(q)}" placeholder="Например: полуавтомат, применить профиль, октава, MP3"><p class="screen-count">Найдено ${found.length} контекстных позиций. ${esc(D.meta.count_note)}</p><div class="tablewrap"><table><thead><tr><th>ID</th><th>Элемент</th><th>Путь</th><th>Действие</th></tr></thead><tbody>${found.map(c=>`<tr><td class="mono">${c.id}</td><td><button class="buttonlabel" data-action="${c.id}">${esc(c.label)}</button><div class="small muted">${esc(c.role)}</div></td><td>${link(c.screen,c.path)}</td><td>${esc(c.effect)}${c.value?`<div class="muted">${esc(c.value)}</div>`:''}</td></tr>`).join('')}</tbody></table></div><div class="panel"><h3>Дополнительные таблицы исходных команд</h3><p>В Controls.json и пакете сохранены 73 команды назначения с 14 группами и 41 команда библиотеки. Для обычного нового профиля назначены только F2/F3/F4; расширенные назначения приведены отдельно.</p></div>`;}
function decisions(){mode='decisions';C.innerHTML=`<div class="crumb">Что изменилось после замечания о R1</div><h1>Что согласуем в R2</h1><div class="context"><b>R1 отклонён.</b> Первые три картинки не являются эталоном. R2 возвращает полуавтомат и обучение на главную, усиливает Rust-компоновку и сохраняет понятную навигацию.</div><div class="flow">${link('P06','Оценка навыка')}${link('P02','Персональная помощь')}${link('P03','Упражнение')}${link('P04','Разбор и повтор')}</div>${D.decisions.map(x=>`<div class="decision"><strong>${x.id} · ${esc(x.title)}</strong><p>${esc(x.decision)}</p></div>`).join('')}<h2>Три режима</h2><div class="tablewrap"><table><tr><th>Режим</th><th>Пользователь</th><th>Программа</th></tr><tr><td>Автоматически</td><td>Выбирает композицию и запускает</td><td>Исполняет выбранную подготовленную партию</td></tr><tr><td>Полуавтоматически</td><td>Играет посильную выделенную часть</td><td>Исполняет сопровождение и меняет только будущую ещё не показанную помощь по результатам завершённых фраз</td></tr><tr><td>Вручную</td><td>Играет самостоятельно</td><td>Показывает подсказки; в выбранном вокальном маршруте ведёт вокал непрерывно или ждёт аккорд</td></tr></table></div><h2>Общие состояния</h2>${D.global_states.map(x=>`<div class="stateline"><strong>${esc(x.name)}</strong>${esc(x.rule)}</div>`).join('')}<h2>После утверждения</h2><ol><li>Зафиксировать точную редакцию и сообщение пользователя, перечислить принятые правки.</li><li>Сохранить изображения, атлас, реестр, решения и контрольные суммы в ${D.meta.target_path}.</li><li>Указать этот комплект как текущий эталон в документации проекта.</li><li>Менять интерфейс по IDs экранов и проверять каждый экран против утверждённого состояния при одинаковом DPI.</li><li>Любое заметное отклонение сначала показать отдельной поправкой к концепту.</li></ol><div class="callout warning">Сейчас статус: ${esc(D.meta.status)}. Запись нового дизайна в репозиторий и реализация по нему ещё не выполнялись.</div>`;window.scrollTo(0,0);}
function actionInfo(id){const c=D.controls.find(x=>x.id===id);if(!c)return;document.getElementById('actionInfo').innerHTML=`<div class="mono">${esc(id)} · ${esc(c.role)}</div><h2>${esc(c.label)}</h2><p class="muted">${esc(c.path)}</p><h3>Действие в будущем приложении</h3><p>${esc(c.effect)}</p>${c.when?`<h3>Когда доступно</h3><p>${esc(c.when)}</p>`:''}${c.value?`<h3>Значение / пример</h3><p>${esc(c.value)}</p>`:''}${c.options?.length?`<p>${c.options.map(esc).join(' · ')}</p>`:''}${c.confirm?'<p class="context">Перед изменением данных требуется конкретное подтверждение.</p>':''}${c.target?`<div class="buttons"><button class="primary" data-screen="${c.target}" data-close-dialog>Перейти к экрану ${c.target}</button></div>`:''}<p class="note">Это описание концепта. Действие с музыкальными файлами, устройствами и игрой не выполняется.</p>`;dialog.showModal();}
document.addEventListener('click',e=>{let t=e.target.closest('[data-screen]');if(t){if(t.hasAttribute('data-close-dialog'))dialog.close();go(t.dataset.screen);return;}t=e.target.closest('[data-tab]');if(t){tab=t.dataset.tab;render();return;}t=e.target.closest('[data-action]');if(t){actionInfo(t.dataset.action);return;}t=e.target.closest('[data-view]');if(t){({overview,registry,decisions})[t.dataset.view]?.();return;}if(e.target.closest('.dialogclose'))dialog.close();});
document.getElementById('screenSearch').addEventListener('input',e=>nav(e.target.value));
document.addEventListener('input',e=>{if(e.target.id==='registrySearch'){const val=e.target.value;const pos=e.target.selectionStart;registry(val);const n=document.getElementById('registrySearch');n.focus();n.setSelectionRange(pos,pos);}});
document.getElementById('navToggle').addEventListener('click',()=>{if(innerWidth<821)document.getElementById('sidebar').classList.toggle('open');else document.getElementById('shell').classList.toggle('wide');});
dialog.addEventListener('click',e=>{if(e.target===dialog)dialog.close()});
const h=location.hash.slice(1);if(BY[h])current=h;render();
</script></body></html>'''
HTML=HTML.replace('__FONT__',font64).replace('__DATA__',json.dumps(doc,ensure_ascii=False).replace('</','<\\/')).replace('__IMAGES__',json.dumps(images))
(OUT/'Pianino_Studio_UI_Concept_R2_RU.html').write_text(HTML,encoding='utf-8')

lines=['# Pianino Studio — объединённый концепт R2','',f"**{metadata['status']} · 26 декабря 2026 · Europe/Moscow.**",'',metadata['scope_note'],'',
 '## Последняя коррекция пользователя','',metadata['latest_user_correction'],'',
 '**Отклонённый R1 не является эталоном.** Основной образ R2 — Rust-шапка, большая партитура с клавиатурой, плотная библиотека и понятная навигация. Полуавтомат и обучение видны с главной.','',
 '## Как просматривать','',
 'Откройте автономный HTML. Выберите экран в оглавлении. Вкладки показывают макет, схему, все кнопки с подменю и состояния. Нажатие элемента открывает описание. Пункт «Реестр» ищет по всем элементам. Файл работает без подключения к интернету; он не исполняет музыку и не управляет игрой.','',
 '## Что берём из двух версий','',
 '| Источник | Сохраняем | Меняем |','|---|---|---|',
 '| Rust | Общая шапка, клавиатура под партитурой, плотный список, современная Neon-графика | Непонятный ряд технических кнопок заменяется видимыми режимами и контекстными действиями |',
 '| Релизная версия | Подписанные адреса каталогов/импорта/настроек, понятные выборы места и способа игры | Не копируем её крупную шапку, тяжёлую боковую библиотеку и весь прежний каркас |','',
 '## Решения на согласование','']
for i,t,d in decisions:lines += [f'### {i}. {t}','',d,'']
lines+=['## Главные режимы','',
 '| Режим | Действие человека | Действие программы |','|---|---|---|',
 '| Автоматически | Выбор и явный старт | Исполнение подготовленной партии |',
 '| Полуавтоматически | Посильная выделенная часть, выбранная по навыку | Сопровождение; изменение будущей ещё не показанной помощи по завершённым фразам |',
 '| Вручную | Самостоятельное исполнение | Подсказки; вокал непрерывный или с ожиданием аккорда в соответствующем маршруте |','',
 '### Что именно означает персональный полуавтомат','',
 'Измеренный профиль содержит скорость, допустимые интервалы/переходы, устойчивые аккорды и временную поправку. Партия делится на ноты человека и программы. Пять фиксированных уровней: Новичок, Лёгкий, Средний, Сложный, Эксперт; шестой вариант — Адаптивный. Выбранный уровень задаёт старт/потолок. Анализ завершённых фраз может упростить будущую ещё не показанную часть после двух слабых фраз; после двух сильных — вернуть сложность только до потолка. Повышение выше него предлагается отдельно после завершения. Промах человека не доигрывается задним числом; сопровождение не получает его очки; темп не меняется одновременно с составом партии.','',
 '**Граница текущей реализации:** в C4 локальный Session использует фиксированный PartProfile; измеренный Skill подключён к фиксированному маршруту Virtual Piano. Адаптивный контроллер есть, но общая персональная игровая связка требует завершения. Это обязательное требование реализации после согласования, а не готовность, подтверждённая картинкой.','',
 '### Обучение','',
 'Оценка навыка → упражнение по нужной руке/участку → разбор ранних, поздних, пропущенных и лишних атак → повтор проблемного фрагмента. Положение, масштаб и темп исходной композиции возвращаются при выходе. Учебная попытка, адаптивная сессия и фиксированный рекорд различаются.','',
 '## Правила компоновки','',
 '- Восемь постоянных разделов: '+', '.join(NAV)+'.',
 '- Основной вид R2: общая шапка сверху; компактная подписанная навигация слева; большая партитура с клавиатурой в центре; плотные строки композиций справа; постоянный транспорт.',
 '- Крупный образец — 1920×1080; контроль также 1366×768, 1024×768 и 880×520. Это целевые размеры для последующей проверки, не доказательство масштабирования реального приложения.',
 '- Рекомендуемые направляющие на большом окне: шапка 56–64 px; навигация 168–192 px; библиотека 240–290 px; промежутки 12–20 px; основной текст 14–16 px. На малом окне подробности занимают центр с явным «Назад».',
 '- Шрифт Manrope; тёмный сине-фиолетовый фон, бирюзовый основной акцент и лавандовое сопровождение. Без постоянного декоративческого мерцания. Фокус и статусы не зависят только от цвета.',
 '- В полуавтомате бирюзовые ноты — человек, фиолетовые — программа; рядом текстовая легенда. Цветовые роли в других режимах подписаны заново, чтобы не путать их с левой/правой рукой.',
 '- У частых действий есть прямой подписанный вход. Детали показываются одной панелью; вложенные списки в реестре описывают доступные команды, а не необходимость показывать их все одновременно.',
 '- Схемы внутренних экранов в HTML фиксируют состав и группировку контролов. Крупные изображения задают художественное направление. Перед реализацией любое замеченное противоречие исправляется в обоих представлениях.',
 '', '## Карта экранов','', '| ID | Раздел | Экран |','|---|---|---|']
for s in data:lines.append(f"| {s['id']} | {s['section']} | {s['title']} |")
lines+=['','## Полный реестр по экранам','',metadata['count_note'],'']
for s in data:
    lines += [f"## {s['id']}. {s['title']}",'',f"**Путь:** {s['path']}",'',s['purpose'],'']
    if s['fields']:
        lines+=['### Поля','', '| ID | Поле | Значение / варианты |','|---|---|---|']
        for f in s['fields']:
            val=str(f.get('value',''))+(' · '+', '.join(map(str,f['options'])) if f.get('options') else '')
            lines.append('| '+ ' | '.join(str(x).replace('|','/').replace('\n',' ') for x in [f['id'],f['label'],val])+' |')
        lines+=['']
    lines+=['### Кнопки и подменю','']
    def md_actions(acts,depth=0):
        for a in acts:
            prefix='  '*depth+'- '
            tx=f"**{a['id']} · {a['label']}** — {a.get('effect','')}"
            if a.get('target'):tx+=f" Экран: {a['target']}."
            if a.get('when'):tx+=f" Доступность: {a['when']}."
            if a.get('confirm'):tx+=' Требуется конкретное подтверждение.'
            lines.append(prefix+tx)
            md_actions(a.get('items',[]),depth+1)
    md_actions(s['actions']);lines+=['','### Состояния и правила','']
    for st in s['states']:lines += [f"- **{st['name']}:** {st['message']} Следующий шаг: {st['next']}"]
    for rule in s['rules']:lines.append('- '+rule)
    lines+=['','**Основания:** '+ '; '.join('`'+x+'`' for x in s['sources'])+'.','']
lines+=['## Протокол согласования и фиксации','',
 'Статус R2 — на согласовании. Ни один экран не объявляется утверждённым без явного ответа пользователя. Ответ об одной главной не означает согласование всех внутренних экранов.','',
 'После утверждения сохранить комплект в `docs/design/pianino-studio/unified-r2/`, записать точное сообщение согласования и перечень принятых правок, добавить `CURRENT_DESIGN.md` со ссылкой на этот каталог. Контрольные суммы изображений, HTML и реестра фиксируются в манифесте. Изменение смысла или расположения после этого оформляется отдельной редакцией концепта.','',
 'При реализации каждый участок ссылается на ID экрана/контрола и проверяется реальным скриншотом в сопоставимом состоянии. Для трёх режимов, обучения, первых действий, игры с акапеллой и ошибки показываются отдельные состояния. Технические тесты не заменяют визуальное соответствие и ручной маршрут новичка.','']
(OUT/'Pianino_Studio_UI_Concept_R2_RU.md').write_text('\n'.join(lines),encoding='utf-8')

for n in ['rust-ui-inventory.md','legacy-ui-and-merge.md','ux-acceptance-matrix.md','library-actions.json','shortcut-actions.json']:
    shutil.copyfile(WORK/n,OUT/'evidence'/n)
for n in ['build_atlas.py','build_pdf.py','root_screens.py','root-screens.json','library-catalog-screens.json','editor-practice-screens.json']:
    shutil.copyfile(WORK/n,OUT/'sources'/n)

approval='''# Согласование R2\n\nСтатус: НЕ УТВЕРЖДЁН.\nДата подготовки: 26 декабря 2026 (Europe/Moscow).\n\nПредыдущие три иллюстрации R1 отклонены пользователем: скрыты персональный полуавтомат и обучение, слишком повторён старый дизайн. В текущий эталон они не включены.\n\n## До публикации концепта в репозиторий\n\n- Получить явное утверждение редакции или внести замечания и повысить редакцию.\n- Зафиксировать точное сообщение пользователя и область утверждения.\n- Обновить изображения, схемы, реестр и манифест согласованно.\n- Сохранить комплект в docs/design/pianino-studio/unified-r2/ либо каталоге следующей редакции.\n- Добавить указатель CURRENT_DESIGN.md.\n\nПоле сообщения согласования: ещё не получено.\nОбласть согласования: не определена.\nКоммит фиксации: отсутствует.\n\nРеализация приложения по этому концепту пока не начиналась. Макет не подтверждает готовность персонального игрового Assist или остальных незакрытых требований.\n'''
(OUT/'APPROVAL_PENDING.md').write_text(approval,encoding='utf-8')
readme=f'''# Pianino Studio — концепт R2\n\nСтатус: на согласовании, 26 декабря 2026.\n\nНачните с Pianino_Studio_UI_Concept_R2_RU.html. Это автономный атлас: {len(data)} экранов/панелей, схемы, все кнопки и подменю, состояния и поиск. Внешние соединения, музыкальное воспроизведение и ввод в игру отсутствуют.\n\nPianino_Studio_UI_Concept_R2_RU.pdf — визуальный обзор.\nPianino_Studio_UI_Concept_R2_RU.md — полная спецификация.\nPianino_Studio_UI_Concept_R2_Controls.json — структурированный реестр с постоянными ID.\nimages/ — только актуальные иллюстрации R2.\nevidence/ — инвентари и матрица проверки.\nAPPROVAL_PENDING.md — состояние согласования.\n\nЭлементы реестра включают повторяющиеся контекстные команды. На главной они не показываются все одновременно.\n\nИсходники Pianino и GitHub Actions в этом этапе не менялись. Сохранение нового концепта в репозиторий — после утверждения пользователем.\n'''
readme += '\n## Просмотр и исходные материалы\n\nHTML содержит изображения, данные и шрифт внутри файла. Его можно скачать и открыть локально. PDF — отдельный визуальный обзор; полные действия всех экранов находятся в HTML, Markdown и JSON. Четыре крупные иллюстрации показывают главную, обучение, полуавтомат и подготовку с акапеллой; остальные поверхности представлены схемами и реестрами.\n\nВ sources/ сохранены сценарии сборки именно этого документа и входные данные. Они относятся к рабочей структуре проекта и требуют настройки путей к шрифтам, изображениям и материалам evidence при переносе. Для просмотра готовых HTML/PDF они не нужны. Это не исходный код приложения Pianino.\n\n## Что проверено\n\nПроверены уникальность ID, ссылки между экранами, синтаксис JavaScript, наличие всех экранов в PDF и отсутствие текстовых блоков за границами его страниц. Отдельные страницы PDF просмотрены после рендеринга. Интерактивная проверка HTML в браузере не выполнена: доступ к локальной странице заблокирован политикой браузера. Проверки приложения, устройств и игры этим комплектом не подтверждаются.\n'
(OUT/'README_RU.md').write_text(readme,encoding='utf-8')
print(json.dumps({'screens':len(data),'controls':len(controls),'actions':sum(c['role']!='Поле' for c in controls),'fields':sum(c['role']=='Поле' for c in controls),'html_bytes':(OUT/'Pianino_Studio_UI_Concept_R2_RU.html').stat().st_size},ensure_ascii=False))
